//! Collection-wide, offline-only Local Deck Find view.
//!
//! The top-level Search navigation slot is intentionally reused while Local Deck is active,
//! but this renderer reads only `local_mode.find`. Online Search state and provider controls are
//! never rendered here.

use ratatui::Frame;
use ratatui::layout::{Alignment, Constraint, Direction, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, Paragraph, Wrap};

use crate::app::{
    App, LocalFindBulkAction, LocalFindBulkConfirm, LocalFindFocus, LocalFindPointerStamp,
    MouseTarget, ScrollSurface, StatusKind,
};
use crate::local::find::{
    LocalFindHit, LocalFindHitId, LocalFindMatchReason, LocalFindScope, LocalFindSort,
};
use crate::theme::ThemeRole as R;
use crate::ui::buttons;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FindWidthTier {
    Wide,
    Medium,
    Sidebar,
    Compact,
    Narrow,
}

fn width_tier(width: u16) -> FindWidthTier {
    match width {
        110.. => FindWidthTier::Wide,
        80..=109 => FindWidthTier::Medium,
        72..=79 => FindWidthTier::Sidebar,
        48..=71 => FindWidthTier::Compact,
        _ => FindWidthTier::Narrow,
    }
}

pub fn render(frame: &mut Frame, app: &App, area: Rect) {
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

    let tier = width_tier(area.width);
    // At the minimum supported 14-row terminal, preserve useful body rows by dropping the action
    // strip. Keep the status row when it owns a drill breadcrumb or a non-docked global toast.
    let dense_height = inner.height <= 12;
    let status_visible = !dense_height
        || app.local_mode.find.drill.is_some()
        || (!app.status.text.is_empty() && !app.control_box_active());
    let rows = Layout::vertical([
        Constraint::Length(if status_visible { 1 } else { 0 }),
        Constraint::Length(3),
        Constraint::Length(1),
        Constraint::Min(1),
        Constraint::Length(if dense_height { 0 } else { 1 }),
        Constraint::Length(crate::ui::control_box::docked_rows(app)),
        Constraint::Length(1),
    ])
    .split(inner);

    render_status(frame, app, rows[0]);
    render_input(frame, app, rows[1], tier);
    render_scope_strip(frame, app, rows[2], tier);
    render_body(frame, app, rows[3], tier);
    render_actions(frame, app, rows[4]);
    crate::ui::control_box::render_docked(frame, app, rows[5]);
    buttons::render_help_button(frame, app, rows[6]);

    app.local_mode.find.refine_popup.rect.set(None);
    if app.local_mode.find.refine_popup.open {
        render_refine_popup(frame, app, inner);
    }
    if let Some(confirm) = &app.local_mode.find.pending_bulk_confirm {
        render_bulk_confirm(frame, app, inner, confirm);
    }
    if app.local_mode.find.pending_rebuild_confirm {
        render_rebuild_confirm(frame, app, inner);
    }
}

fn render_status(frame: &mut Frame, app: &App, area: Rect) {
    if area.is_empty() {
        return;
    }
    // Match normal Search: a global action/scan toast owns this band while no docked player title
    // exists to show it. Local activity returns as soon as the transient status clears.
    if crate::ui::status_band_active(app) {
        crate::ui::render_status_band(frame, app, area);
        return;
    }
    let find = &app.local_mode.find;
    let count = find.drill.as_ref().map_or_else(
        || {
            find.snapshot
                .as_ref()
                .map_or(0, |snapshot| snapshot.total_hits)
        },
        |d| d.track_ids.len(),
    );
    let activity = if app.local_mode.index.loading {
        "index loading"
    } else if find.searching {
        "searching..."
    } else if app.local_mode.index.scanning {
        "scan running"
    } else if find.parse_error.is_some() {
        "query needs attention"
    } else {
        "offline"
    };
    let count = if count == 1 {
        "1 result".to_owned()
    } else {
        format!("{count} results")
    };
    let title = find
        .drill
        .as_ref()
        .map(|drill| format!("{}  /  {}", "LOCAL FIND", drill.title))
        .unwrap_or_else(|| "LOCAL FIND".to_owned());
    let line = Line::from(vec![
        Span::styled(
            format!(" {title} "),
            app.theme.style(R::Accent).add_modifier(Modifier::BOLD),
        ),
        Span::styled("  -  ", app.theme.style(R::TextMuted)),
        Span::styled(activity, app.theme.style(R::TextMuted)),
        Span::styled("  -  ", app.theme.style(R::TextMuted)),
        Span::styled(count, app.theme.style(R::TextMuted)),
    ]);
    frame.render_widget(Paragraph::new(line), area);
}

fn render_input(frame: &mut Frame, app: &App, area: Rect, tier: FindWidthTier) {
    if area.is_empty() {
        return;
    }
    let scope_width = match tier {
        FindWidthTier::Wide => 14,
        FindWidthTier::Medium | FindWidthTier::Sidebar => 12,
        FindWidthTier::Compact => 11,
        FindWidthTier::Narrow => 9,
    };
    let (scope_area, input_area, submit_area, refine_area) = match tier {
        FindWidthTier::Wide | FindWidthTier::Medium | FindWidthTier::Sidebar => {
            let submit_w = if tier == FindWidthTier::Wide { 10 } else { 8 };
            let refine_w = if tier == FindWidthTier::Wide { 12 } else { 10 };
            let cols = Layout::horizontal([
                Constraint::Length(scope_width),
                Constraint::Min(12),
                Constraint::Length(submit_w),
                Constraint::Length(refine_w),
            ])
            .split(area);
            (cols[0], cols[1], Some(cols[2]), Some(cols[3]))
        }
        FindWidthTier::Compact => {
            let cols = Layout::horizontal([
                Constraint::Length(scope_width),
                Constraint::Min(8),
                Constraint::Length(8),
            ])
            .split(area);
            (cols[0], cols[1], Some(cols[2]), None)
        }
        FindWidthTier::Narrow => {
            let cols = Layout::horizontal([Constraint::Length(scope_width), Constraint::Min(1)])
                .split(area);
            (cols[0], cols[1], None, None)
        }
    };
    render_scope_chip(frame, app, scope_area, tier);

    let focused = app.local_mode.find.focus == LocalFindFocus::Input;
    let border = if focused {
        R::BorderFocused
    } else {
        R::BorderMuted
    };
    let title = if tier == FindWidthTier::Narrow {
        format!(" {} ", "Find")
    } else {
        format!(" {} ", "Find local collection")
    };
    let block = Block::default()
        .title(title)
        .borders(Borders::ALL)
        .border_style(app.theme.style(border))
        .style(app.theme.style(R::TextPrimary));
    let input = &app.local_mode.find.query;
    let content_width = block.inner(input_area).width as usize;
    let paragraph = if focused && app.local_mode.find.select_all && !input.is_empty() {
        let selected = Style::default()
            .fg(app.theme.color(R::SelectionFg))
            .bg(app.theme.color(R::SelectionBg));
        let visible = crate::ui::text::tail_to_width(input, content_width);
        Paragraph::new(Line::from(Span::styled(visible, selected)))
    } else if focused {
        let cursor = app.local_mode.find.input_cursor.byte_index(input);
        let window = crate::ui::text::editable_window(input, cursor, content_width);
        Paragraph::new(Line::from(vec![
            Span::styled(window.before, app.theme.style(R::TextPrimary)),
            crate::ui::anim::caret_span(
                app,
                app.theme.style(R::TextPrimary),
                app.theme.color(R::Background),
            ),
            Span::styled(window.after, app.theme.style(R::TextPrimary)),
        ]))
    } else {
        Paragraph::new(crate::ui::text::tail_to_width(input, content_width))
            .style(app.theme.style(R::TextPrimary))
    };
    frame.render_widget(paragraph.block(block), input_area);
    app.register_mouse_button(input_area, MouseTarget::LocalFindInput);

    if let Some(area) = submit_area {
        render_bar_button(
            frame,
            app,
            area,
            if tier == FindWidthTier::Wide {
                " Find "
            } else {
                "Find"
            },
            MouseTarget::LocalFindSubmit,
            R::Accent,
        );
    }
    if let Some(area) = refine_area {
        render_bar_button(
            frame,
            app,
            area,
            if tier == FindWidthTier::Wide {
                " Refine "
            } else {
                "Refine"
            },
            MouseTarget::LocalFindRefineOpen,
            R::TextPrimary,
        );
    }
}

/// Local Find's left chip occupies the same visual role as normal Search's provider chip, but it
/// opens the local scope/sort editor and can never select an online source.
fn render_scope_chip(frame: &mut Frame, app: &App, area: Rect, tier: FindWidthTier) {
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(app.theme.style(R::BorderMuted))
        .style(app.theme.style(R::TextPrimary));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let label = if matches!(tier, FindWidthTier::Compact | FindWidthTier::Narrow) {
        scope_short_label(app.local_mode.find.scope)
    } else {
        scope_label(app.local_mode.find.scope)
    };
    let label = crate::ui::text::truncate_owned_to_width(format!("{label}▾"), inner.width as usize);
    frame.render_widget(
        Paragraph::new(
            Line::from(label)
                .style(app.theme.style(R::Accent).add_modifier(Modifier::BOLD))
                .alignment(Alignment::Center),
        ),
        inner,
    );
    app.register_mouse_button(area, MouseTarget::LocalFindRefineOpen);
}

fn render_bar_button(
    frame: &mut Frame,
    app: &App,
    area: Rect,
    label: &str,
    target: MouseTarget,
    role: R,
) {
    if area.is_empty() {
        return;
    }
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(app.theme.style(R::BorderMuted))
        .style(app.theme.style(R::TextPrimary));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    frame.render_widget(
        Paragraph::new(Line::from(label).style(app.theme.style(role).add_modifier(Modifier::BOLD)))
            .alignment(Alignment::Center),
        inner,
    );
    app.register_mouse_button(area, target);
}

fn render_scope_strip(frame: &mut Frame, app: &App, area: Rect, tier: FindWidthTier) {
    if area.is_empty() {
        return;
    }
    let find = &app.local_mode.find;
    let error = find.parse_error.as_deref();
    let effective_sort = find
        .snapshot
        .as_ref()
        .map_or(find.sort, |snapshot| snapshot.sort);
    let text = if let Some(error) = error {
        format!("! {error}  -  {}", "previous results kept")
    } else if tier == FindWidthTier::Narrow {
        format!(
            "{} - {} - / {}",
            scope_label(find.scope),
            sort_label(effective_sort),
            "refine"
        )
    } else {
        format!(
            "{}: {}   {}: {}   {}",
            "Scope",
            scope_label(find.scope),
            "Sort",
            sort_label(effective_sort),
            "offline index only"
        )
    };
    let role = if error.is_some() {
        R::Error
    } else {
        R::TextMuted
    };
    let shown = crate::ui::text::truncate_owned_to_width(text, area.width as usize);
    frame.render_widget(
        Paragraph::new(Line::from(shown).style(app.theme.style(role))).alignment(Alignment::Center),
        area,
    );
    app.register_mouse_button(area, MouseTarget::LocalFindRefineOpen);
}

fn render_body(frame: &mut Frame, app: &App, area: Rect, tier: FindWidthTier) {
    if area.is_empty() {
        return;
    }
    app.bridges.list_viewport_rows.set(area.height);
    if app.local_mode.find.query.trim().is_empty() && app.local_mode.find.drill.is_none() {
        render_launchpad(frame, app, area, tier);
        return;
    }
    if app.local_mode.find.drill.is_some() {
        render_results_and_details(frame, app, area, tier, true);
        return;
    }
    if app.local_mode.index.index.is_empty() && app.local_mode.index.loading {
        render_centered_message(
            frame,
            app,
            area,
            "Loading the Local Deck index...",
            R::Accent,
        );
        return;
    }
    if app.local_mode.index.index.is_empty() && app.local_mode.index.scanning {
        render_centered_message(frame, app, area, "Scanning local audio...", R::Accent);
        return;
    }
    match app.local_mode.find.snapshot.as_ref() {
        Some(snapshot) if snapshot.total_hits > 0 => {
            render_results_and_details(frame, app, area, tier, false)
        }
        _ if app.local_mode.find.searching => {
            render_centered_message(frame, app, area, "Searching the local index...", R::Accent)
        }
        _ if unknown_command(app) => render_unknown_command(frame, app, area),
        _ if app.local_mode.index.index.is_empty()
            && app.status.kind == StatusKind::Error
            && !app.status.text.is_empty() =>
        {
            render_message_with_recovery(frame, app, area, &app.status.text, R::Error)
        }
        _ => render_no_results(frame, app, area),
    }
}

fn unknown_command(app: &App) -> bool {
    app.local_mode
        .find
        .snapshot
        .as_ref()
        .and_then(|snapshot| snapshot.query.command.as_ref())
        .is_some_and(|command| command.exact.is_none() && command.suggestions.is_empty())
}

fn render_results_and_details(
    frame: &mut Frame,
    app: &App,
    area: Rect,
    tier: FindWidthTier,
    drill: bool,
) {
    if tier == FindWidthTier::Wide && area.width >= 72 {
        let panes = Layout::new(
            Direction::Horizontal,
            [Constraint::Percentage(68), Constraint::Percentage(32)],
        )
        .split(area);
        render_result_list(frame, app, panes[0], tier, drill);
        render_selection_details(frame, app, panes[1]);
    } else {
        render_result_list(frame, app, area, tier, drill);
    }
}

fn render_result_list(frame: &mut Frame, app: &App, area: Rect, tier: FindWidthTier, drill: bool) {
    let len = app.local_find_rows_len();
    if len == 0 || area.is_empty() {
        return;
    }
    let cursor = app.local_mode.find.selected.min(len - 1);
    let visible = area.height as usize;
    let start = app.bridges.local_find_scroll.resolve(
        cursor,
        area.height,
        len,
        crate::ui::scroll::SCROLLOFF,
    );
    let row_width = area.width.saturating_sub(1);
    let stamp = app.local_find_pointer_stamp();

    if drill {
        for (visible_index, index) in (start..len).take(visible).enumerate() {
            let Some(track) = app.local_find_drill_track_at(index) else {
                continue;
            };
            let content = format_track_row(track, tier);
            render_result_row(
                frame,
                app,
                Rect {
                    x: area.x,
                    y: area.y + visible_index as u16,
                    width: row_width,
                    height: 1,
                },
                index,
                cursor,
                &stamp,
                content,
            );
        }
    } else if let Some(snapshot) = &app.local_mode.find.snapshot {
        // Flat lookup is bounded by the six groups; never walk `0..start` at the tail of a 50k
        // result merely to paint one viewport.
        for (visible_index, index) in (start..len).take(visible).enumerate() {
            let Some(hit) = snapshot.hit_at(index) else {
                continue;
            };
            let Some((scope, group_index, group_len)) = group_meta(snapshot, index) else {
                continue;
            };
            let content = format_hit_row(hit, scope, group_index, group_len, tier);
            render_result_row(
                frame,
                app,
                Rect {
                    x: area.x,
                    y: area.y + visible_index as u16,
                    width: row_width,
                    height: 1,
                },
                index,
                cursor,
                &stamp,
                content,
            );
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
        ScrollSurface::LocalFind,
        len,
        start,
        visible,
    );
}

fn group_meta(
    snapshot: &crate::local::find::LocalFindSnapshot,
    mut index: usize,
) -> Option<(LocalFindScope, usize, usize)> {
    for group in &snapshot.groups {
        if index < group.hits.len() {
            return Some((group.scope, index, group.hits.len()));
        }
        index = index.saturating_sub(group.hits.len());
    }
    None
}

#[allow(clippy::too_many_arguments)]
fn render_result_row(
    frame: &mut Frame,
    app: &App,
    area: Rect,
    index: usize,
    cursor: usize,
    stamp: &LocalFindPointerStamp,
    content: String,
) {
    let selected = index == cursor;
    let marker = if selected { "> " } else { "  " };
    let body_width = area.width as usize;
    let text = if selected {
        let mut text = crate::ui::anim::selected_marquee(
            app,
            ScrollSurface::LocalFind,
            index,
            content.as_str(),
            body_width.saturating_sub(3),
        );
        text.insert_str(0, marker);
        crate::ui::text::truncate_owned_to_width(text, body_width)
    } else {
        crate::ui::text::truncate_owned_to_width(format!("{marker}{content}"), body_width)
    };
    let style = if selected {
        crate::ui::selection_highlight(app)
    } else {
        app.theme.style(R::TextPrimary)
    };
    frame.render_widget(Paragraph::new(Line::from(text).style(style)), area);
    app.register_mouse_button(
        area,
        MouseTarget::LocalFindRow {
            index,
            stamp: stamp.clone(),
        },
    );
}

fn format_hit_row(
    hit: &LocalFindHit,
    scope: LocalFindScope,
    group_index: usize,
    group_len: usize,
    tier: FindWidthTier,
) -> String {
    let kind = hit_kind_label(hit);
    let compact = matches!(tier, FindWidthTier::Compact | FindWidthTier::Narrow);
    let group = if compact {
        format!("[{kind} {}/{}]", group_index + 1, group_len)
    } else if group_index == 0 {
        format!("[{} · {group_len}] [{kind}]", scope_label(scope))
    } else {
        format!("[{kind}]")
    };
    let playlist = matches!(&hit.id, LocalFindHitId::Playlist(_));
    let count = match (playlist, hit.locally_playable_count, hit.total_track_count) {
        (true, local, total) => format!("{local}/{total} {}", "local"),
        (false, 0, 0) => String::new(),
        (false, local, total) if local != total => format!("{local}/{total}"),
        (false, _, 1) => String::new(),
        (false, local, _) => format!("{local} {}", "tracks"),
    };
    let reason = match hit.match_reason {
        Some(LocalFindMatchReason::PlaylistName) => "name match",
        Some(LocalFindMatchReason::ResolvedLocalTrack) => "local track match",
        None => "",
    };
    // Playlist safety metadata leads the row so truncation can only remove descriptive text,
    // never the offline projection count or match reason.
    if playlist {
        let reason = if reason.is_empty() {
            String::new()
        } else {
            format!(" · {reason}")
        };
        let secondary = if hit.secondary.trim().is_empty() {
            String::new()
        } else {
            format!(" · {}", hit.secondary.trim())
        };
        let group_count = if compact {
            format!(" · {}/{}", group_index + 1, group_len)
        } else if group_index == 0 {
            format!(" · [{} · {group_len}]", scope_label(scope))
        } else {
            String::new()
        };
        return format!(
            "[{kind}] {count}{reason}{group_count} · {}{secondary}",
            hit.label
        );
    }
    let count = if count.is_empty() {
        String::new()
    } else {
        format!("  {count}")
    };
    let year = hit
        .year
        .map_or_else(String::new, |year| format!("  {year}"));
    let secondary = if hit.secondary.trim().is_empty() {
        String::new()
    } else if tier == FindWidthTier::Narrow {
        format!(" - {}", hit.secondary.trim())
    } else {
        format!("  -  {}", hit.secondary.trim())
    };
    format!("{group} {}{secondary}{year}{count}", hit.label)
}

fn hit_kind_label(hit: &LocalFindHit) -> &'static str {
    match &hit.id {
        LocalFindHitId::Track(_) => "Track",
        LocalFindHitId::Album(_) => "Album",
        LocalFindHitId::Artist(_) => "Artist",
        LocalFindHitId::Genre(_) => "Genre",
        LocalFindHitId::Folder(_) => "Folder",
        LocalFindHitId::Playlist(_) => "Playlist",
        LocalFindHitId::Command(_) => "Command",
    }
}

fn format_track_row(track: &crate::local::LocalTrack, tier: FindWidthTier) -> String {
    let kind = "Track";
    let artist = track.display_artist();
    let album = track.album.as_deref().unwrap_or_default();
    let duration = track.duration_ms.map(format_duration).unwrap_or_default();
    match tier {
        FindWidthTier::Narrow => format!("[{kind}] {} - {artist}", track.display_title()),
        FindWidthTier::Compact | FindWidthTier::Sidebar => {
            format!(
                "[{kind}] {}  -  {artist}  {duration}",
                track.display_title()
            )
        }
        FindWidthTier::Medium | FindWidthTier::Wide => format!(
            "[{kind}] {}  -  {artist}  -  {album}  {duration}",
            track.display_title()
        ),
    }
}

fn render_selection_details(frame: &mut Frame, app: &App, area: Rect) {
    if area.is_empty() {
        return;
    }
    let block = Block::default()
        .title(format!(" {} ", "Selection"))
        .borders(Borders::LEFT)
        .border_style(app.theme.style(R::BorderMuted))
        .style(app.theme.style(R::TextPrimary));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let mut lines = Vec::new();
    if let Some(track) = app.local_find_drill_track_at(app.local_mode.find.selected) {
        lines.push(Line::from(Span::styled(
            track.display_title(),
            app.theme.style(R::Accent).add_modifier(Modifier::BOLD),
        )));
        lines.push(Line::from(track.display_artist()).style(app.theme.style(R::TextMuted)));
        if let Some(album) = &track.album {
            lines.push(Line::from(album.clone()).style(app.theme.style(R::TextMuted)));
        }
        lines.push(
            Line::from(track.path.display().to_string()).style(app.theme.style(R::TextMuted)),
        );
    } else if let Some(hit) = app.local_find_hit_at(app.local_mode.find.selected) {
        lines.push(Line::from(Span::styled(
            hit.label.clone(),
            app.theme.style(R::Accent).add_modifier(Modifier::BOLD),
        )));
        if !hit.secondary.is_empty() {
            lines.push(Line::from(hit.secondary.clone()).style(app.theme.style(R::TextMuted)));
        }
        if let Some(year) = hit.year {
            lines.push(
                Line::from(format!("{}: {year}", "Year")).style(app.theme.style(R::TextMuted)),
            );
        }
        lines.push(
            Line::from(format!(
                "{}: {}/{}",
                "Playable", hit.locally_playable_count, hit.total_track_count
            ))
            .style(app.theme.style(R::TextMuted)),
        );
        if let Some(reason) = hit.match_reason {
            let reason = match reason {
                LocalFindMatchReason::PlaylistName => "Playlist name",
                LocalFindMatchReason::ResolvedLocalTrack => "Resolved local track",
            };
            lines.push(
                Line::from(format!("{}: {reason}", "Matched by"))
                    .style(app.theme.style(R::TextMuted)),
            );
        }
    }
    lines.push(Line::from(""));
    lines.push(Line::from("Enter open/play  a add").style(app.theme.style(R::TextMuted)));
    lines.push(Line::from("P play  A add all").style(app.theme.style(R::TextMuted)));
    frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: true }), inner);
}

const LAUNCHPAD: [&str; 7] = [
    "1  Recently added",
    "2  Local-only",
    "3  Lossless",
    "4  Missing artist",
    "5  Missing album",
    "6  No embedded cover",
    "r  Rescan",
];

fn render_launchpad(frame: &mut Frame, app: &App, area: Rect, tier: FindWidthTier) {
    if app.local_mode.index.index.is_empty() {
        render_recovery(frame, app, area);
        return;
    }
    if area.is_empty() {
        return;
    }
    let title = Rect { height: 1, ..area };
    frame.render_widget(
        Paragraph::new("Start with a smart view, type a query, or use >commands")
            .alignment(Alignment::Center)
            .style(app.theme.style(R::TextMuted)),
        title,
    );
    let options = Rect {
        y: area.y.saturating_add(1),
        height: area.height.saturating_sub(1),
        ..area
    };
    if options.is_empty() {
        return;
    }
    // These are reducer rows (Up/Down moves one item), so keep a vertical list even at wide
    // widths. A centered column avoids stretching short launch actions across the whole screen;
    // short terminals scroll the selected row into view.
    let max_width = match tier {
        FindWidthTier::Wide => 60,
        FindWidthTier::Medium | FindWidthTier::Sidebar => 54,
        FindWidthTier::Compact | FindWidthTier::Narrow => options.width,
    };
    let list = centered_column(options, max_width);
    let selected = app.local_mode.find.selected.min(LAUNCHPAD.len() - 1);
    let start = app.bridges.local_find_scroll.resolve(
        selected,
        list.height,
        LAUNCHPAD.len(),
        crate::ui::scroll::SCROLLOFF,
    );
    let row_width = list.width.saturating_sub(1);
    let stamp = app.local_find_pointer_stamp();
    for (visible, (index, label)) in LAUNCHPAD
        .iter()
        .enumerate()
        .skip(start)
        .take(list.height as usize)
        .enumerate()
    {
        let rect = Rect {
            x: list.x,
            y: list.y + visible as u16,
            width: row_width,
            height: 1,
        };
        let selected = app.local_mode.find.focus == LocalFindFocus::Results
            && app.local_mode.find.selected == index;
        let marker = if selected { "> " } else { "  " };
        let shown = crate::ui::text::truncate_owned_to_width(
            format!("{marker}{label}"),
            rect.width.saturating_sub(1) as usize,
        );
        frame.render_widget(
            Paragraph::new(Line::from(shown).style(local_find_row_style(app, selected))),
            rect,
        );
        app.register_mouse_button(
            rect,
            MouseTarget::LocalFindLaunchpad {
                index,
                stamp: stamp.clone(),
            },
        );
    }
    render_local_find_scrollbar(frame, app, list, LAUNCHPAD.len(), start);
}

fn render_recovery(frame: &mut Frame, app: &App, area: Rect) {
    if area.is_empty() {
        return;
    }
    let actions = recovery_rows(app, false);
    let message_height = area.height.saturating_sub(actions.len() as u16);
    let message_area = Rect {
        height: message_height,
        ..area
    };
    let options = Rect {
        y: area.y + message_height,
        height: area.height.saturating_sub(message_height),
        ..area
    };
    let (message, role) = if app.local_mode.index.loading {
        ("Loading the Local Deck index...".to_owned(), R::Accent)
    } else if app.local_mode.index.scanning {
        ("Scanning local audio...".to_owned(), R::Accent)
    } else if app.status.kind == StatusKind::Error && !app.status.text.is_empty() {
        (app.status.text.clone(), R::Error)
    } else {
        ("No local music is indexed yet.".to_owned(), R::TextMuted)
    };
    if !message_area.is_empty() {
        frame.render_widget(
            Paragraph::new(message)
                .alignment(Alignment::Center)
                .wrap(Wrap { trim: true })
                .style(app.theme.style(role)),
            message_area,
        );
    }
    render_recovery_rows(frame, app, options, &actions);
}

fn render_no_results(frame: &mut Frame, app: &App, area: Rect) {
    if area.is_empty() {
        return;
    }
    let query = crate::ui::text::truncate_owned_to_width(
        app.local_mode.find.query.clone(),
        area.width.saturating_sub(8) as usize,
    );
    let text = format!(
        "No local items match \"{query}\". Use the scope chip, or press Down then / to refine."
    );
    render_message_with_recovery(frame, app, area, &text, R::TextMuted);
}

fn render_unknown_command(frame: &mut Frame, app: &App, area: Rect) {
    let query = crate::ui::text::truncate_owned_to_width(
        app.local_mode.find.query.clone(),
        area.width.saturating_sub(10) as usize,
    );
    let text = format!("Unknown Local command: {query}. Try > tracks, > rescan, or > scan errors.");
    render_message_with_recovery(frame, app, area, &text, R::Error);
}

fn render_message_with_recovery(frame: &mut Frame, app: &App, area: Rect, text: &str, role: R) {
    let actions = recovery_rows(app, true);
    render_message_with_rows(frame, app, area, text, role, &actions);
}

fn render_message_with_rows(
    frame: &mut Frame,
    app: &App,
    area: Rect,
    text: &str,
    role: R,
    actions: &[(usize, &str)],
) {
    if area.is_empty() {
        return;
    }
    let message_height = area.height.saturating_sub(actions.len() as u16);
    let message_area = Rect {
        height: message_height,
        ..area
    };
    let options = Rect {
        y: area.y + message_height,
        height: area.height.saturating_sub(message_height),
        ..area
    };
    if !message_area.is_empty() {
        render_centered_message(frame, app, message_area, text, role);
    }
    render_recovery_rows(frame, app, options, actions);
}

fn recovery_rows(app: &App, include_clear: bool) -> Vec<(usize, &'static str)> {
    app.local_find_recovery_actions(include_clear)
        .into_iter()
        .filter_map(|action| {
            let label = match action {
                6 => "r  Rescan",
                7 => "c  Clear query",
                8 => "+  Add music folder",
                9 => "!  View scan errors",
                _ => return None,
            };
            Some((action, label))
        })
        .collect()
}

fn render_recovery_rows(frame: &mut Frame, app: &App, area: Rect, actions: &[(usize, &str)]) {
    if area.is_empty() || actions.is_empty() {
        return;
    }
    let list = centered_column(area, 52);
    let cursor = app.local_mode.find.selected.min(actions.len() - 1);
    let start = app.bridges.local_find_scroll.resolve(
        cursor,
        list.height,
        actions.len(),
        crate::ui::scroll::SCROLLOFF,
    );
    let row_width = list.width.saturating_sub(1);
    let stamp = app.local_find_pointer_stamp();
    for (visible, (position, (target, label))) in actions
        .iter()
        .enumerate()
        .skip(start)
        .take(list.height as usize)
        .enumerate()
    {
        let selected = app.local_mode.find.focus == LocalFindFocus::Results && cursor == position;
        let marker = if selected { "> " } else { "  " };
        let text = crate::ui::text::truncate_owned_to_width(
            format!("{marker}{label}"),
            row_width.saturating_sub(1) as usize,
        );
        let rect = Rect {
            x: list.x,
            y: list.y + visible as u16,
            width: row_width,
            height: 1,
        };
        let style = if !selected && *target == 6 {
            app.theme.style(R::Accent).add_modifier(Modifier::BOLD)
        } else {
            local_find_row_style(app, selected)
        };
        frame.render_widget(Paragraph::new(Line::from(text).style(style)), rect);
        app.register_mouse_button(
            rect,
            MouseTarget::LocalFindLaunchpad {
                index: *target,
                stamp: stamp.clone(),
            },
        );
    }
    render_local_find_scrollbar(frame, app, list, actions.len(), start);
}

fn render_local_find_scrollbar(frame: &mut Frame, app: &App, area: Rect, len: usize, start: usize) {
    buttons::render_list_scrollbar(
        frame,
        app,
        Rect {
            x: area.right().saturating_sub(1),
            y: area.y,
            width: 1,
            height: area.height,
        },
        ScrollSurface::LocalFind,
        len,
        start,
        area.height as usize,
    );
}

fn centered_column(area: Rect, max_width: u16) -> Rect {
    let width = area.width.min(max_width);
    Rect {
        x: area.x + area.width.saturating_sub(width) / 2,
        width,
        ..area
    }
}

fn render_centered_message(frame: &mut Frame, app: &App, area: Rect, text: &str, role: R) {
    frame.render_widget(
        Paragraph::new(text)
            .alignment(Alignment::Center)
            .wrap(Wrap { trim: true })
            .style(app.theme.style(role)),
        area,
    );
}

fn render_actions(frame: &mut Frame, app: &App, area: Rect) {
    if area.is_empty() {
        return;
    }
    let text = if app.local_mode.find.focus == LocalFindFocus::Input {
        "Enter search  Down results  Esc back"
    } else {
        "Enter open/play  a add  P play  A add all  s shuffle all  / refine  Esc back"
    };
    let shown = crate::ui::text::truncate_owned_to_width(text.to_owned(), area.width as usize);
    frame.render_widget(
        Paragraph::new(Line::from(shown).style(app.theme.style(R::TextMuted)))
            .alignment(Alignment::Center),
        area,
    );
}

fn render_refine_popup(frame: &mut Frame, app: &App, area: Rect) {
    let popup = centered_fixed(area, 70, 15);
    if popup.is_empty() {
        return;
    }
    app.local_mode.find.refine_popup.rect.set(Some(popup));
    crate::ui::render_modal_background(frame, app, popup);
    let block = Block::default()
        .title(" Refine Local Find ")
        .borders(Borders::ALL)
        .border_style(crate::ui::popup_style(app, R::Accent).add_modifier(Modifier::BOLD))
        .style(crate::ui::popup_style(app, R::TextPrimary));
    let inner = block.inner(popup);
    let rows = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Min(3),
        Constraint::Length(1),
    ])
    .split(inner);
    let help = refine_help_lines(rows[2].width as usize);
    let offset = app
        .local_mode
        .find
        .refine_popup
        .help_scroll
        .view(rows[2].height, help.len());
    let block = if help.len() > rows[2].height as usize {
        block.title_bottom(
            Line::from(" PgUp/PgDn scroll ")
                .right_aligned()
                .style(crate::ui::popup_style(app, R::TextMuted)),
        )
    } else {
        block
    };
    frame.render_widget(block, popup);

    render_refine_value(
        frame,
        app,
        rows[0],
        0,
        "Scope",
        scope_label(app.local_mode.find.refine_popup.draft_scope),
    );
    render_refine_value(
        frame,
        app,
        rows[1],
        1,
        "Sort",
        sort_label(app.local_mode.find.refine_popup.draft_sort),
    );

    frame.render_widget(
        Paragraph::new(help)
            .scroll((offset.min(u16::MAX as usize) as u16, 0))
            .style(crate::ui::popup_style(app, R::TextMuted)),
        rows[2],
    );

    let actions =
        Layout::horizontal([Constraint::Percentage(50), Constraint::Percentage(50)]).split(rows[3]);
    let (apply, cancel) = if rows[3].width < 32 {
        ("Enter apply", "Esc cancel")
    } else {
        ("Apply (Enter)", "Cancel (Esc)")
    };
    render_refine_action(frame, app, actions[0], 2, apply);
    render_refine_action(frame, app, actions[1], 3, cancel);
    crate::ui::seal_popup_background(frame, app, popup);
    crate::ui::mark_art_rows_for_popup(frame, app, popup);
}

fn refine_help_lines(width: usize) -> Vec<Line<'static>> {
    let rows = [
        "Fields: t: title · ar: artist · al: album · aa: album artist",
        "g: genre · path: filename/path · fmt: audio format",
        "Year: year:1990 or year:1990..1999",
        "Properties: is:downloaded/local-only/lossless",
        "Missing: missing:artist/album/cover",
        "Sort: sort:relevance/title/artist/album/year/recent",
        "Use quotes for phrases. Start with > for safe Local commands.",
    ];
    rows.into_iter()
        .flat_map(|row| crate::ui::text::wrap_to_width(row, width))
        .map(Line::from)
        .collect()
}

fn render_refine_value(
    frame: &mut Frame,
    app: &App,
    area: Rect,
    row: usize,
    label: &str,
    value: &str,
) {
    let selected = app.local_mode.find.refine_popup.row == row;
    let style = popup_row_style(app, selected);
    let marker = if selected { ">" } else { " " };
    let text = format!("{marker} {label}:  < {value} >");
    frame.render_widget(Paragraph::new(Line::from(text).style(style)), area);
    app.register_mouse_button(area, MouseTarget::LocalFindRefineRow(row));
}

fn render_refine_action(frame: &mut Frame, app: &App, area: Rect, row: usize, label: &str) {
    let selected = app.local_mode.find.refine_popup.row == row;
    frame.render_widget(
        Paragraph::new(label)
            .alignment(Alignment::Center)
            .style(popup_row_style(app, selected)),
        area,
    );
    app.register_mouse_button(area, MouseTarget::LocalFindRefineRow(row));
}

fn popup_row_style(app: &App, selected: bool) -> Style {
    if selected {
        Style::default()
            .fg(app.theme.color(R::SelectionFg))
            .bg(app.theme.color(R::SelectionBg))
            .add_modifier(Modifier::BOLD)
    } else {
        crate::ui::popup_style(app, R::TextPrimary)
    }
}

fn local_find_row_style(app: &App, selected: bool) -> Style {
    if selected {
        crate::ui::selection_highlight(app)
    } else {
        app.theme.style(R::TextPrimary)
    }
}

fn render_rebuild_confirm(frame: &mut Frame, app: &App, area: Rect) {
    let popup = centered_fixed(area, 68, 9);
    if popup.is_empty() {
        return;
    }
    frame.render_widget(Clear, popup);
    crate::ui::render_modal_background(frame, app, popup);
    let block = Block::default()
        .title(" Full Local index rebuild ")
        .borders(Borders::ALL)
        .border_style(crate::ui::confirm_border_style(app))
        .style(crate::ui::popup_style(app, R::TextPrimary));
    let inner = block.inner(popup);
    frame.render_widget(block, popup);
    let rows = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(4),
        Constraint::Min(1),
    ])
    .split(inner);
    frame.render_widget(
        Paragraph::new("Rebuild the complete Local Deck index? The last committed index stays searchable until the new scan finishes.")
        .alignment(Alignment::Center)
        .wrap(Wrap { trim: true })
        .style(crate::ui::popup_style(app, R::TextPrimary)),
        rows[1],
    );
    let segs = [
        buttons::Seg::button(MouseTarget::ConfirmLocalFindRebuild, " Rebuild (Enter) "),
        buttons::Seg::label("    "),
        buttons::Seg::button(MouseTarget::CancelLocalFindRebuild, " Cancel (Esc) "),
    ];
    buttons::render_segments(
        frame,
        app,
        rows[2],
        &segs,
        crate::ui::confirm_button_style(app),
        crate::ui::confirm_gap_style(app),
        Alignment::Center,
    );
    crate::ui::seal_popup_background(frame, app, popup);
    crate::ui::mark_art_rows_for_popup(frame, app, popup);
}

fn render_bulk_confirm(frame: &mut Frame, app: &App, area: Rect, confirm: &LocalFindBulkConfirm) {
    let popup = centered_fixed(area, 68, 9);
    if popup.is_empty() {
        return;
    }
    frame.render_widget(Clear, popup);
    crate::ui::render_modal_background(frame, app, popup);
    let block = Block::default()
        .title(" Queue capacity ")
        .borders(Borders::ALL)
        .border_style(crate::ui::confirm_border_style(app))
        .style(crate::ui::popup_style(app, R::TextPrimary));
    let inner = block.inner(popup);
    frame.render_widget(block, popup);
    let rows = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(4),
        Constraint::Min(1),
    ])
    .split(inner);
    let action = match confirm.action {
        LocalFindBulkAction::Play => "play",
        LocalFindBulkAction::Enqueue => "add",
        LocalFindBulkAction::ShufflePlay => "shuffle-play",
    };
    let omitted = confirm
        .track_ids
        .len()
        .saturating_sub(confirm.accepted_count);
    let prompt = if confirm.capacity_recalculated {
        format!(
            "Queue changed. {action} {} of {} tracks and omit {omitted}?",
            confirm.accepted_count,
            confirm.track_ids.len()
        )
    } else {
        format!(
            "{action} the first {} of {} tracks and omit {omitted}?",
            confirm.accepted_count,
            confirm.track_ids.len(),
        )
    };
    frame.render_widget(
        Paragraph::new(prompt)
            .alignment(Alignment::Center)
            .wrap(Wrap { trim: true })
            .style(crate::ui::popup_style(app, R::TextPrimary)),
        rows[1],
    );
    let segs = [
        buttons::Seg::button(MouseTarget::ConfirmLocalFindBulk, " Continue (Enter) "),
        buttons::Seg::label("    "),
        buttons::Seg::button(MouseTarget::CancelLocalFindBulk, " Cancel (Esc) "),
    ];
    buttons::render_segments(
        frame,
        app,
        rows[2],
        &segs,
        crate::ui::confirm_button_style(app),
        crate::ui::confirm_gap_style(app),
        Alignment::Center,
    );
    crate::ui::seal_popup_background(frame, app, popup);
    crate::ui::mark_art_rows_for_popup(frame, app, popup);
}

fn centered_fixed(area: Rect, width: u16, height: u16) -> Rect {
    let width = width.min(area.width.saturating_sub(2).max(1));
    let height = height.min(area.height.saturating_sub(2).max(1));
    Rect {
        x: area.x + area.width.saturating_sub(width) / 2,
        y: area.y + area.height.saturating_sub(height) / 2,
        width,
        height,
    }
    .intersection(area)
}

fn scope_label(scope: LocalFindScope) -> &'static str {
    match scope {
        LocalFindScope::All => "All",
        LocalFindScope::Tracks => "Tracks",
        LocalFindScope::Albums => "Albums",
        LocalFindScope::Artists => "Artists",
        LocalFindScope::Genres => "Genres",
        LocalFindScope::Folders => "Folders",
        LocalFindScope::Playlists => "Playlists",
    }
}

fn scope_short_label(scope: LocalFindScope) -> &'static str {
    match scope {
        LocalFindScope::All => "All",
        LocalFindScope::Tracks => "Tracks",
        LocalFindScope::Albums => "Albums",
        LocalFindScope::Artists => "Artists",
        LocalFindScope::Genres => "Genres",
        LocalFindScope::Folders => "Folders",
        LocalFindScope::Playlists => "Lists",
    }
}

fn sort_label(sort: LocalFindSort) -> &'static str {
    match sort {
        LocalFindSort::Relevance => "Relevance",
        LocalFindSort::Title => "Title",
        LocalFindSort::Artist => "Artist",
        LocalFindSort::Album => "Album",
        LocalFindSort::Year => "Year",
        LocalFindSort::Recent => "Recent",
    }
}

fn format_duration(ms: u64) -> String {
    let total = ms / 1_000;
    let hours = total / 3_600;
    let minutes = (total % 3_600) / 60;
    let seconds = total % 60;
    if hours == 0 {
        format!("{minutes}:{seconds:02}")
    } else {
        format!("{hours}:{minutes:02}:{seconds:02}")
    }
}

#[cfg(test)]
#[path = "local_find_tests.rs"]
mod tests;
