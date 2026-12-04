//! The library view: saved tracks, recent history, and local download-folder audio.
//!
//! Rows are formatted per frame. The underlying collections are bounded and only the
//! visible window is laid out by ratatui, so there's no need to pre-format into state.

use ratatui::Frame;
use ratatui::layout::{Alignment, Constraint, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph};
use unicode_width::UnicodeWidthStr;

use crate::app::{App, LibrarySource, LibraryTab, MouseTarget, ScrollSurface};
use crate::library::FavoriteLookup;
use crate::theme::ThemeRole as R;
use crate::ui::buttons;

pub fn render(frame: &mut Frame, app: &App, area: Rect) {
    if !app.local_dedicated_mode && app.server.library.source == LibrarySource::OpenSubsonic {
        super::server_library::render(frame, app, area);
        return;
    }
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(app.theme.style(R::BorderPrimary))
        .style(app.theme.style(R::TextPrimary));
    let inner = block.inner(area);
    frame.render_widget(block, area);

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
        Constraint::Length(1),                                        // tab bar
        Constraint::Length(1),                                        // spacer
        Constraint::Min(0),                                           // list
        Constraint::Length(crate::ui::control_box::docked_rows(app)), // docked player bar
        Constraint::Length(1),                                        // help
    ])
    .split(inner);

    let playlists_root = app.playlists_root();
    let library_rows_len = app.library_rows_len();

    render_tabs(frame, app, rows[0]);
    // The filter prompt rides the spacer row when active, so opening it never reflows the
    // list. At the Playlists root the match count is playlists, not songs.
    if app.library_ui.filter_editing || !app.library_ui.filter_query.is_empty() {
        let matches = if playlists_root {
            app.filtered_playlists().len()
        } else {
            library_rows_len
        };
        render_filter(frame, app, rows[1], matches);
    } else if crate::ui::status_band_active(app) {
        // A transient status ("Added 2 tracks to …", the create-a-playlist nudge) rides the
        // spacer row so Library actions are visible without leaving the screen. It
        // auto-clears after STATUS_TTL via the global StatusTick, like the Search band.
        crate::ui::render_status_band(frame, app, rows[1]);
    } else if app.effective_library_tab() == LibraryTab::Playlists
        && app.library_ui.open_playlist.is_some()
    {
        // Inside an opened playlist the spacer row carries a clickable breadcrumb back
        // to the playlist list.
        render_playlist_breadcrumb(frame, app, rows[1]);
    } else {
        // Keep the source selector visible without adding a row or reflowing the local list.
        super::server_library::render_source_selector(frame, app, rows[1]);
    }
    if playlists_root {
        render_playlist_list(frame, app, rows[2]);
    } else {
        let favorite_lookup = app.favorite_lookup();
        render_list(frame, app, rows[2], library_rows_len, &favorite_lookup);
    }
    crate::ui::control_box::render_docked(frame, app, rows[3]);

    buttons::render_help_button(frame, app, rows[4]);
}

fn render_tabs(frame: &mut Frame, app: &App, area: Rect) {
    // Each tab is a click target. Walk left to right tracking the x cursor with the same
    // cell-width math ratatui lays the spans out with, so the hit rects line up exactly.
    let mut spans = Vec::new();
    let mut x = area.x;
    let tabs = app.library_tabs();
    let active_tab = if app.library_tab_available(app.library_ui.tab) {
        app.library_ui.tab
    } else {
        tabs[0]
    };
    let counts: Vec<usize> = tabs
        .iter()
        .copied()
        .map(|t| app.library_count_for(t))
        .collect();
    let full_width: u16 = tabs
        .iter()
        .copied()
        .zip(counts.iter().copied())
        .enumerate()
        .map(|(i, (t, count))| {
            let label = format!(" {} ({count}) ", t.label());
            buttons::text_width(&label).saturating_add((i > 0) as u16 * 2)
        })
        .sum();
    let compact = full_width > area.width;
    for (i, (t, count)) in tabs.iter().copied().zip(counts).enumerate() {
        if i > 0 {
            spans.push(Span::raw("  "));
            x = x.saturating_add(2);
        }
        let tab_label = if compact {
            t.compact_label()
        } else {
            t.label()
        };
        let label = format!(" {tab_label} ({count}) ");
        let w = buttons::text_width(&label);
        let area_right = area.x.saturating_add(area.width);
        if x < area_right {
            app.register_mouse_button(
                Rect {
                    x,
                    y: area.y,
                    width: w.min(area_right.saturating_sub(x)),
                    height: 1,
                },
                MouseTarget::LibraryTab(t),
            );
        }
        x = x.saturating_add(w);
        let style = if active_tab == t {
            // A brief accent wash right after a tab/screen switch (identity when off).
            crate::ui::anim::active_tab_style(
                app,
                crate::ui::anim::TabPop::Inner,
                Style::default()
                    .fg(app.theme.color(R::SelectionFg))
                    .bg(app.theme.color(R::SelectionBg))
                    .add_modifier(Modifier::BOLD),
            )
        } else {
            app.theme.style(R::TextMuted)
        };
        spans.push(Span::styled(label, style));
    }
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
}

/// The in-library filter prompt: `filter: <query>█  [N matches]` while typing, or
/// `filter: <query>  (Esc to clear)` once committed. Rendered borderless on the spacer row.
fn render_filter(frame: &mut Frame, app: &App, area: Rect, matches: usize) {
    let editing = app.library_ui.filter_editing;
    let query = &app.library_ui.filter_query;
    let hint = if matches == 0 {
        "  (no matches)".to_owned()
    } else if editing {
        format!("  [{matches} matches]")
    } else {
        "  (Esc to clear)".to_owned()
    };
    let label = "filter: ";
    let mut spans = vec![Span::styled(label, app.theme.style(R::TextMuted))];
    if editing {
        let width = (area.width as usize)
            .saturating_sub(UnicodeWidthStr::width(label) + UnicodeWidthStr::width(hint.as_str()));
        let cursor = app.library_ui.filter_cursor.byte_index(query);
        let window = crate::ui::text::editable_window(query, cursor, width);
        spans.extend([
            Span::styled(window.before, app.theme.style(R::TextPrimary)),
            crate::ui::anim::caret_span(
                app,
                app.theme.style(R::Accent),
                app.theme.color(R::Background),
            ),
            Span::styled(window.after, app.theme.style(R::TextPrimary)),
        ]);
    } else {
        spans.push(Span::styled(query.clone(), app.theme.style(R::TextPrimary)));
    }
    spans.push(Span::styled(hint, app.theme.style(R::TextMuted)));
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
}

/// The message for an empty list: a filtered-to-nothing list gets a filter-specific message,
/// not the per-tab "empty" hint.
fn empty_list_message(app: &App) -> String {
    if !app.library_ui.filter_query.is_empty() {
        format!("No tracks match \"{}\".", app.library_ui.filter_query)
    } else if app.library_ui.tab == LibraryTab::Playlists {
        // The root level never reaches here (it renders via `render_playlist_list`),
        // so this is an opened-but-empty playlist. Built from the live keymap so a
        // rebind updates the hint in lock-step.
        let add = app.keymap.label_for_display(
            crate::keymap::KeyContext::Library,
            crate::keymap::Action::AddToPlaylist,
            false,
        );
        let gem = app.keymap.label_for_display(
            crate::keymap::KeyContext::Playlists,
            crate::keymap::Action::OpenAi,
            false,
        );
        format!(
            "This playlist is empty — press {add} on any song to add it here, or ask DJAI ({gem})."
        )
    } else {
        match app.library_ui.tab {
            LibraryTab::All => "No library tracks yet — play, favorite, or download something.",
            LibraryTab::Favorites => "No favorites yet — press f on a track to save it.",
            LibraryTab::History => "No history yet — play something.",
            LibraryTab::RadioFavorites => {
                "No radio favorites yet — press f on a Radio Browser station."
            }
            LibraryTab::Radio => {
                "No recent radio stations yet — play one from Radio Browser search."
            }
            LibraryTab::Downloads => "No downloaded tracks found in the download folder.",
            // Handled by the keymap-aware branch above; benign fallback for exhaustiveness.
            LibraryTab::Playlists => "This playlist is empty.",
        }
        .to_owned()
    }
}

fn render_list(
    frame: &mut Frame,
    app: &App,
    area: Rect,
    len: usize,
    favorite_lookup: &FavoriteLookup<'_>,
) {
    // Record the viewport height so PageUp/PageDown can move by a screenful (see app::page_step).
    app.bridges.list_viewport_rows.set(area.height);

    if len == 0 {
        frame.render_widget(
            Paragraph::new(
                Line::from(empty_list_message(app)).style(app.theme.style(R::TextMuted)),
            ),
            area,
        );
        return;
    }

    if area.height == 0 || area.width < 4 {
        return;
    }

    // Rows are rendered by hand (like the queue window) so a mouse drag can highlight the
    // inclusive anchor..=cursor range and each deletable row can carry a trailing ✗ button.
    // The All tab is an aggregate view (a track may live in several tabs at once), so it has
    // no per-row delete — manage tracks from their own Favorites/History/Downloads tab.
    let cursor = app.library_ui.selected.min(len - 1);
    let sel_lo = cursor.min(app.library_ui.anchor);
    let sel_hi = cursor.max(app.library_ui.anchor);
    // Ctrl/Cmd-picked rows override the contiguous range while any exist (they ARE the
    // effective selection then — see `LibraryView::picked`).
    let picked = &app.library_ui.picked;
    let row_selected = |i: usize| {
        if picked.is_empty() {
            i >= sel_lo && i <= sel_hi
        } else {
            picked.contains(&i)
        }
    };
    let deletable = app.library_ui.tab != LibraryTab::All;
    let del_w: u16 = if deletable { 2 } else { 0 };

    // The wheel scrolls this viewport freely (decoupled from the cursor); the render only
    // nudges it to keep a keyboard-moved cursor on-screen with a margin — see `ui::scroll`.
    let visible = area.height as usize;
    let start =
        app.bridges
            .library_scroll
            .resolve(cursor, area.height, len, crate::ui::scroll::SCROLLOFF);

    // Two always-rendered 2-cell prefixes ("▶ " / "♥ ") so text never shifts as the cursor
    // or favourite state changes, plus one trailing blank cell of breathing room.
    const ROW_GUTTER: usize = 4;
    const ROW_RIGHT_MARGIN: usize = 1;
    let body_w = area.width.saturating_sub(del_w) as usize;
    let render_rows = app.library_render_window(start, visible);
    for (vis, song) in render_rows.into_iter().enumerate() {
        let i = start + vis;
        let Some(song) = song else {
            continue;
        };
        let y = area.y + vis as u16;
        let selected = row_selected(i);
        let marker = if i == cursor { "▶ " } else { "  " };
        let heart = if favorite_lookup.is_favorite(&song.video_id) {
            "♥ "
        } else {
            "  "
        };
        // Title and artist, then the duration in its own right-aligned column.
        let row_w = body_w.saturating_sub(ROW_GUTTER + ROW_RIGHT_MARGIN);
        // The cursor row marquees when clipped (the gutter stays put) so the full text stays
        // readable even in a sliver-narrow window; every other row clips with `…`.
        let marquee = (i == cursor).then(|| {
            crate::ui::anim::selected_marquee(
                app,
                ScrollSurface::Library,
                i,
                &app.library_row_text_at(i, song),
                crate::ui::track_row::body_width(&song.duration, row_w),
            )
        });

        let base = if selected {
            crate::ui::selection_highlight(app)
        } else {
            app.theme.style(R::TextPrimary)
        };
        // Artist and duration recede, except on a highlighted row, which reads as one block.
        let muted = if selected {
            Style::default()
        } else {
            app.theme.style(R::TextMuted)
        };
        let title = app.display_title(song);
        let artist = app.display_artist(song);
        // Rows cascade in top-to-bottom right after a tab/view switch (identity when off).
        let base = crate::ui::anim::stagger_style(app, crate::app::Mode::Library, vis, base);
        let row = Rect {
            x: area.x,
            y,
            width: area.width,
            height: 1,
        };
        let buf = frame.buffer_mut();
        let (x, _) = buf.set_stringn(row.x, y, marker, usize::from(row.width), base);
        let rem = usize::from(row.right().saturating_sub(x));
        let (x, _) = buf.set_stringn(x, y, heart, rem, base);
        let rem = usize::from(row.right().saturating_sub(x));
        crate::ui::track_row::render_to_buf(
            buf,
            x,
            y,
            row_w.min(rem),
            title.as_ref(),
            artist.as_ref(),
            &song.duration,
            marquee.as_deref(),
            base,
            muted,
        );

        // The row body selects (single-click) / plays (double-click).
        let body_rect = Rect {
            x: row.x,
            y,
            width: row.width.saturating_sub(del_w),
            height: 1,
        };
        app.register_mouse_button(body_rect, MouseTarget::ListRow(i));

        if deletable {
            // Trailing ✗ delete button, kept on the row's highlight when selected.
            let del_x = row.x + row.width.saturating_sub(del_w);
            let del_rect = Rect {
                x: del_x,
                y,
                width: del_w,
                height: 1,
            };
            // On a highlighted row the ✗ takes the selection's text color; red on the
            // selection background fell to about 1.1:1.
            let mut del_style = app.theme.style(R::Error);
            if selected {
                del_style = Style::default()
                    .fg(app.theme.color(R::SelectionFg))
                    .bg(app.theme.color(R::SelectionBg));
            }
            let buf = frame.buffer_mut();
            if let Some(cell) = buf.cell_mut((del_x, y)) {
                cell.set_symbol("✗").set_style(del_style);
            }
            app.register_mouse_button(del_rect, MouseTarget::LibraryDel(i));
        }
    }

    // Scrollbar on the right border, tracking the viewport position; hidden when the list fits.
    buttons::render_list_scrollbar(
        frame,
        app,
        Rect {
            x: area.right(),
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

/// The Playlists tab's root level: one row per local playlist (`▶ ♪ Name — N tracks`),
/// cursor-only highlight (no multi-select range — playlist actions are single-row), a
/// trailing ✗ that asks before deleting the playlist, and the shared Library scrollbar.
fn render_playlist_list(frame: &mut Frame, app: &App, area: Rect) {
    // Record the viewport height so PageUp/PageDown can move by a screenful (see app::page_step).
    app.bridges.list_viewport_rows.set(area.height);

    let rows = app.filtered_playlists();
    if rows.is_empty() {
        let msg: String = if !app.library_ui.filter_query.is_empty() {
            format!("No playlists match \"{}\".", app.library_ui.filter_query)
        } else {
            // Built from the live keymap so a rebind updates the hint in lock-step.
            let key = app.keymap.label_for_display(
                crate::keymap::KeyContext::Playlists,
                crate::keymap::Action::PlaylistCreate,
                false,
            );
            format!("No playlists yet — press {key} to create one.")
        };
        frame.render_widget(
            Paragraph::new(Line::from(msg).style(app.theme.style(R::TextMuted))),
            area,
        );
        return;
    }

    if area.height == 0 || area.width < 4 {
        return;
    }

    let len = rows.len();
    let cursor = app.library_ui.selected.min(len - 1);
    let del_w: u16 = 2;
    let visible = area.height as usize;
    let start =
        app.bridges
            .library_scroll
            .resolve(cursor, area.height, len, crate::ui::scroll::SCROLLOFF);

    let body_w = area.width.saturating_sub(del_w) as usize;
    for (vis, (i, playlist)) in rows
        .iter()
        .enumerate()
        .skip(start)
        .take(visible)
        .enumerate()
    {
        let y = area.y + vis as u16;
        let selected = i == cursor;
        let marker = if selected { "▶ " } else { "  " };
        let count = playlist.songs.len();
        let text = {
            let noun = if count == 1 { "track" } else { "tracks" };
            format!("♪ {} — {count} {noun}", playlist.name)
        };
        // Long playlist names on the cursor row marquee like the track lists do.
        let text = if selected {
            crate::ui::anim::selected_marquee(
                app,
                ScrollSurface::Library,
                i,
                &text,
                body_w.saturating_sub(3),
            )
        } else {
            text
        };
        let body = crate::ui::text::truncate_owned_to_width(
            format!("{marker}{text}"),
            body_w.saturating_sub(1),
        );

        let base = if selected {
            crate::ui::selection_highlight(app)
        } else {
            app.theme.style(R::TextPrimary)
        };
        // Playlist rows cascade too (same Library reveal window as the track lists).
        let base = crate::ui::anim::stagger_style(app, crate::app::Mode::Library, vis, base);
        let row = Rect {
            x: area.x,
            y,
            width: area.width,
            height: 1,
        };
        frame.render_widget(Paragraph::new(Line::from(body).style(base)), row);

        // The row body selects (single-click) / opens (double-click).
        let body_rect = Rect {
            x: row.x,
            y,
            width: row.width.saturating_sub(del_w),
            height: 1,
        };
        app.register_mouse_button(body_rect, MouseTarget::ListRow(i));

        // Trailing ✗: asks before deleting the whole playlist.
        let del_rect = Rect {
            x: row.x + row.width.saturating_sub(del_w),
            y,
            width: del_w,
            height: 1,
        };
        let mut del_style = app.theme.style(R::Error);
        if selected {
            del_style = del_style.bg(app.theme.color(R::SelectionBg));
        }
        frame.render_widget(Paragraph::new(Line::from("✗").style(del_style)), del_rect);
        app.register_mouse_button(del_rect, MouseTarget::LibraryDel(i));
    }

    buttons::render_list_scrollbar(
        frame,
        app,
        Rect {
            x: area.right(),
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

/// The opened-playlist breadcrumb on the spacer row: `⟵ Name — N tracks  (q: back)`.
/// Clicking it returns to the playlist list (same as Back).
fn render_playlist_breadcrumb(frame: &mut Frame, app: &App, area: Rect) {
    let Some(playlist) = app
        .library_ui
        .open_playlist
        .as_ref()
        .and_then(|key| app.playlists.find(key))
    else {
        return;
    };
    let back_key = app.keymap.label_for_display(
        crate::keymap::KeyContext::Playlists,
        crate::keymap::Action::Back,
        false,
    );
    let count = playlist.songs.len();
    let text = {
        let noun = if count == 1 { "track" } else { "tracks" };
        format!("⟵ {} — {count} {noun}  ({back_key}: back)", playlist.name)
    };
    let w = buttons::text_width(&text).min(area.width);
    frame.render_widget(
        Paragraph::new(Line::from(text).style(app.theme.style(R::TextMuted))),
        area,
    );
    app.register_mouse_button(
        Rect {
            x: area.x,
            y: area.y,
            width: w,
            height: 1,
        },
        MouseTarget::PlaylistBack,
    );
}

/// The create-playlist popup ("new window", per UX request): a centered card with a name
/// input, committed with Enter / the Create button, cancelled with Esc / Cancel / a click
/// outside. Buttons publish `ConfirmPlaylistCreate` / `CancelPlaylistCreate` hit rects.
pub fn render_playlist_create(frame: &mut Frame, app: &App, area: Rect) {
    let Some(name) = app.library_ui.create_input.as_ref() else {
        return;
    };
    let popup = centered_fixed(area, 56, 8);
    crate::ui::render_modal_background(frame, app, popup);

    let block = Block::default()
        .title(" ♪ New playlist ")
        .borders(Borders::ALL)
        .border_style(crate::ui::popup_style(app, R::Accent).add_modifier(Modifier::BOLD))
        .style(crate::ui::popup_style(app, R::TextPrimary));
    let inner = block.inner(popup);
    frame.render_widget(block, popup);

    let rows = Layout::vertical([
        Constraint::Length(1), // spacer
        Constraint::Length(1), // input
        Constraint::Length(1), // spacer
        Constraint::Min(1),    // buttons
    ])
    .split(inner);

    // `name: <typed>█` — the filter prompt's visual language, inside the popup.
    let label = "  name: ";
    let cursor = app.library_ui.create_cursor.byte_index(name);
    let shown = crate::ui::text::editable_window(
        name,
        cursor,
        (rows[1].width as usize).saturating_sub(UnicodeWidthStr::width(label)),
    );
    let input = Line::from(vec![
        Span::styled(label, crate::ui::popup_style(app, R::TextMuted)),
        Span::styled(shown.before, crate::ui::popup_style(app, R::TextPrimary)),
        crate::ui::anim::caret_span(
            app,
            crate::ui::popup_style(app, R::Accent),
            crate::ui::popup_bg(app),
        ),
        Span::styled(shown.after, crate::ui::popup_style(app, R::TextPrimary)),
    ]);
    frame.render_widget(Paragraph::new(input), rows[1]);

    let segs = [
        buttons::Seg::button(MouseTarget::ConfirmPlaylistCreate, " Create (Enter) "),
        buttons::Seg::label("    "),
        buttons::Seg::button(MouseTarget::CancelPlaylistCreate, " Cancel (Esc) "),
    ];
    buttons::render_segments(
        frame,
        app,
        rows[3],
        &segs,
        crate::ui::popup_style(app, R::Accent).add_modifier(Modifier::BOLD),
        crate::ui::popup_style(app, R::Accent).add_modifier(Modifier::BOLD),
        Alignment::Center,
    );
    crate::ui::seal_popup_background(frame, app, popup);
    crate::ui::mark_art_rows_for_popup(frame, app, popup);
}

/// The "add to playlist" picker popup, drawn over whichever screen opened it: pick an
/// existing playlist (or the trailing "New playlist…" row, which flips to an inline name
/// entry) for the pending song(s). Rows publish `PlaylistPickRow` hit rects; the name
/// entry publishes `ConfirmPickerCreate` / `CancelPickerCreate`.
pub fn render_playlist_picker(frame: &mut Frame, app: &App, area: Rect) {
    let Some(picker) = app.playlist_picker.as_ref() else {
        return;
    };
    let playlists = app.playlists.list();
    let rows_total = playlists.len() + 1; // + "New playlist…"
    let visible = rows_total.min(8);
    let h = (visible as u16 + 6).min(area.height);
    let popup = centered_fixed(area, 56, h);
    crate::ui::render_modal_background(frame, app, popup);

    let block = Block::default()
        .title(" ♪ Add to playlist ")
        .borders(Borders::ALL)
        .border_style(crate::ui::popup_style(app, R::Accent).add_modifier(Modifier::BOLD))
        .style(crate::ui::popup_style(app, R::TextPrimary));
    let inner = block.inner(popup);
    frame.render_widget(block, popup);

    let rows = Layout::vertical([
        Constraint::Length(1), // what's being added
        Constraint::Min(1),    // list / name entry
        Constraint::Length(1), // hint / buttons
    ])
    .split(inner);

    // "adding: <title>" for one song, "adding: N tracks" for a selection.
    let subject = if picker.songs.len() == 1 {
        app.display_title(&picker.songs[0]).into_owned()
    } else {
        format!("{} tracks", picker.songs.len())
    };
    let subject = crate::ui::text::truncate_owned_to_width(
        format!("{}{subject}", "  adding: "),
        inner.width as usize,
    );
    frame.render_widget(
        Paragraph::new(Line::from(subject).style(crate::ui::popup_style(app, R::TextMuted))),
        rows[0],
    );

    if let Some(name) = picker.naming.as_ref() {
        // Phase two: the inline new-playlist name entry.
        let label = "  name: ";
        let cursor = picker.naming_cursor.byte_index(name);
        let shown = crate::ui::text::editable_window(
            name,
            cursor,
            (rows[1].width as usize).saturating_sub(UnicodeWidthStr::width(label)),
        );
        let input = Line::from(vec![
            Span::styled(label, crate::ui::popup_style(app, R::TextMuted)),
            Span::styled(shown.before, crate::ui::popup_style(app, R::TextPrimary)),
            crate::ui::anim::caret_span(
                app,
                crate::ui::popup_style(app, R::Accent),
                crate::ui::popup_bg(app),
            ),
            Span::styled(shown.after, crate::ui::popup_style(app, R::TextPrimary)),
        ]);
        frame.render_widget(Paragraph::new(input), rows[1]);

        let segs = [
            buttons::Seg::button(MouseTarget::ConfirmPickerCreate, " Create + add (Enter) "),
            buttons::Seg::label("    "),
            buttons::Seg::button(MouseTarget::CancelPickerCreate, " Back (Esc) "),
        ];
        buttons::render_segments(
            frame,
            app,
            rows[2],
            &segs,
            crate::ui::popup_style(app, R::Accent).add_modifier(Modifier::BOLD),
            crate::ui::popup_style(app, R::Accent).add_modifier(Modifier::BOLD),
            Alignment::Center,
        );
    } else {
        // Phase one: the playlist list (+ trailing "New playlist…" row), cursor-windowed.
        let list_h = rows[1].height as usize;
        let start = picker.cursor.saturating_sub(list_h.saturating_sub(1));
        for (vis, i) in (start..rows_total).take(list_h).enumerate() {
            let y = rows[1].y + vis as u16;
            let selected = i == picker.cursor;
            let marker = if selected { "▶ " } else { "  " };
            let body = if i < playlists.len() {
                let p = &playlists[i];
                let count = p.songs.len();
                {
                    let noun = if count == 1 { "track" } else { "tracks" };
                    format!("{marker}♪ {} — {count} {noun}", p.name)
                }
            } else {
                format!("{marker}{}", "＋ New playlist…")
            };
            let body = crate::ui::text::truncate_owned_to_width(body, rows[1].width as usize);
            let style = if selected {
                crate::ui::selection_highlight(app)
            } else {
                crate::ui::popup_style(app, R::TextPrimary)
            };
            let row = Rect {
                x: rows[1].x,
                y,
                width: rows[1].width,
                height: 1,
            };
            frame.render_widget(Paragraph::new(Line::from(body).style(style)), row);
            app.register_mouse_button(row, MouseTarget::PlaylistPickRow(i));
        }
        frame.render_widget(
            Paragraph::new("↑↓ move · Enter add · n new · Esc close")
                .alignment(Alignment::Center)
                .style(crate::ui::popup_style(app, R::TextMuted)),
            rows[2],
        );
    }
    crate::ui::seal_popup_background(frame, app, popup);
    crate::ui::mark_art_rows_for_popup(frame, app, popup);
}

/// A modal confirming deletion of a whole playlist. The tracks themselves are untouched
/// (they may still live in favorites/history/downloads), but the list is gone at once, so
/// it's gated like the download delete — Enter/`y`/Delete button confirm, anything else
/// cancels. Buttons publish `ConfirmPlaylistDelete` / `CancelPlaylistDelete` hit rects.
pub fn render_confirm_playlist_delete(frame: &mut Frame, app: &App, area: Rect) {
    let Some(key) = app.library_ui.confirm_playlist_delete.as_ref() else {
        return;
    };
    let (name, count) = app
        .playlists
        .find(key)
        .map(|p| (p.name.clone(), p.songs.len()))
        .unwrap_or_else(|| (key.clone(), 0));
    let popup = centered_fixed(area, 56, 9);
    crate::ui::render_modal_background(frame, app, popup);

    let block = Block::default()
        .title(" ⚠ Delete playlist ")
        .borders(Borders::ALL)
        .border_style(crate::ui::popup_style(app, R::Error).add_modifier(Modifier::BOLD))
        .style(crate::ui::popup_style(app, R::TextPrimary));
    let inner = block.inner(popup);
    frame.render_widget(block, popup);

    let rows = Layout::vertical([
        Constraint::Length(1), // spacer
        Constraint::Length(1), // prompt
        Constraint::Length(1), // detail
        Constraint::Length(1), // spacer
        Constraint::Min(1),    // buttons
    ])
    .split(inner);

    let prompt = {
        let noun = if count == 1 { "track" } else { "tracks" };
        format!("Delete \"{name}\" ({count} {noun})?")
    };
    let prompt = crate::ui::text::truncate_owned_to_width(prompt, inner.width as usize);
    frame.render_widget(
        Paragraph::new(prompt)
            .alignment(Alignment::Center)
            .style(crate::ui::popup_style(app, R::TextPrimary)),
        rows[1],
    );
    frame.render_widget(
        Paragraph::new("The tracks themselves are not deleted.")
            .alignment(Alignment::Center)
            .style(crate::ui::popup_style(app, R::TextMuted)),
        rows[2],
    );

    let segs = [
        buttons::Seg::button(MouseTarget::ConfirmPlaylistDelete, " Delete (Enter) "),
        buttons::Seg::label("    "),
        buttons::Seg::button(MouseTarget::CancelPlaylistDelete, " Cancel (Esc) "),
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

/// A modal confirming deletion of downloaded files from disk. Deleting a real file is
/// irreversible, so it's gated behind an explicit choice — Enter/`y` or the Delete button
/// confirm, Esc or a click elsewhere cancels. The buttons publish `ConfirmDelete` /
/// `CancelDelete` hit rects so the modal is fully usable by mouse as well as keyboard.
pub fn render_confirm_delete(frame: &mut Frame, app: &App, area: Rect) {
    let count = app.library_ui.confirm_delete.as_ref().map_or(0, Vec::len);
    let popup = centered_fixed(area, 56, 9);
    crate::ui::render_modal_background(frame, app, popup);

    let block = Block::default()
        .title(" ⚠ Delete downloaded files ")
        .borders(Borders::ALL)
        .border_style(crate::ui::popup_style(app, R::Error).add_modifier(Modifier::BOLD))
        .style(crate::ui::popup_style(app, R::TextPrimary));
    let inner = block.inner(popup);
    frame.render_widget(block, popup);

    let rows = Layout::vertical([
        Constraint::Length(1), // spacer
        Constraint::Length(1), // prompt
        Constraint::Length(1), // detail
        Constraint::Length(1), // spacer
        Constraint::Min(1),    // buttons
    ])
    .split(inner);

    let prompt = {
        let noun = if count == 1 { "file" } else { "files" };
        format!("Delete {count} downloaded {noun} from disk?")
    };
    frame.render_widget(
        Paragraph::new(prompt)
            .alignment(Alignment::Center)
            .style(crate::ui::popup_style(app, R::TextPrimary)),
        rows[1],
    );
    frame.render_widget(
        Paragraph::new("This permanently removes the actual files.")
            .alignment(Alignment::Center)
            .style(crate::ui::popup_style(app, R::TextMuted)),
        rows[2],
    );

    let segs = [
        buttons::Seg::button(MouseTarget::ConfirmDelete, " Delete (Enter) "),
        buttons::Seg::label("    "),
        buttons::Seg::button(MouseTarget::CancelDelete, " Cancel (Esc) "),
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

/// A modal confirming a bulk download ("Download N songs?"), raised by a drag-selected range
/// (`d`) or a whole list/playlist (`Shift+D`). The batch is already deduped, so `N` is the real
/// number of fetches. Enter/`y` or the Download button confirm; Esc or a click elsewhere
/// cancels. Publishes `ConfirmDownload` / `CancelDownload` hit rects for mouse use.
pub fn render_confirm_download(frame: &mut Frame, app: &App, area: Rect) {
    let count = app.library_ui.confirm_download.as_ref().map_or(0, Vec::len);
    let popup = centered_fixed(area, 56, 9);
    crate::ui::render_modal_background(frame, app, popup);

    let block = Block::default()
        .title(" ⬇ Download songs ")
        .borders(Borders::ALL)
        .border_style(crate::ui::popup_style(app, R::Accent).add_modifier(Modifier::BOLD))
        .style(crate::ui::popup_style(app, R::TextPrimary));
    let inner = block.inner(popup);
    frame.render_widget(block, popup);

    let rows = Layout::vertical([
        Constraint::Length(1), // spacer
        Constraint::Length(1), // prompt
        Constraint::Length(1), // detail
        Constraint::Length(1), // spacer
        Constraint::Min(1),    // buttons
    ])
    .split(inner);

    let prompt = {
        let noun = if count == 1 { "song" } else { "songs" };
        format!("Download {count} {noun}?")
    };
    frame.render_widget(
        Paragraph::new(prompt)
            .alignment(Alignment::Center)
            .style(crate::ui::popup_style(app, R::TextPrimary)),
        rows[1],
    );
    frame.render_widget(
        Paragraph::new("Already-downloaded tracks are skipped.")
            .alignment(Alignment::Center)
            .style(crate::ui::popup_style(app, R::TextMuted)),
        rows[2],
    );

    let segs = [
        buttons::Seg::button(MouseTarget::ConfirmDownload, " Download (Enter) "),
        buttons::Seg::label("    "),
        buttons::Seg::button(MouseTarget::CancelDownload, " Cancel (Esc) "),
    ];
    buttons::render_segments(
        frame,
        app,
        rows[4],
        &segs,
        crate::ui::popup_style(app, R::Accent).add_modifier(Modifier::BOLD),
        crate::ui::popup_style(app, R::Accent).add_modifier(Modifier::BOLD),
        Alignment::Center,
    );
    crate::ui::seal_popup_background(frame, app, popup);
    crate::ui::mark_art_rows_for_popup(frame, app, popup);
}

/// A `w`×`h` rect centered in `area`, clamped so it never exceeds the available space.
fn centered_fixed(area: Rect, w: u16, h: u16) -> Rect {
    let w = w.min(area.width);
    let h = h.min(area.height);
    Rect {
        x: area.x + area.width.saturating_sub(w) / 2,
        y: area.y + area.height.saturating_sub(h) / 2,
        width: w,
        height: h,
    }
}
