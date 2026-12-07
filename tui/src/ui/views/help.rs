//! The `?` help overlay: a centered cheat-sheet of every keybinding, drawn on top of the
//! active view. Content is generated from the live [`crate::keymap::KeyMap`], so it always
//! reflects the current (possibly remapped) keys. Toggled by `Action::ToggleHelp`.

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Modifier;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph};

use crate::app::{ActiveSearchSurface, App, Mode};
use crate::keymap::{self, Action, KeyContext, KeyMap};
use crate::theme::ThemeRole as R;

/// Render the cheat-sheet as a centered popup over `area`.
pub fn render(frame: &mut Frame, app: &App, area: Rect) {
    render_sheet(
        frame,
        app,
        area,
        " Help · keybindings ",
        (80, 80),
        SheetStyle::Compact,
        help_groups(app),
    );
}

/// Render the mouse cheat-sheet as a centered popup over `area`.
pub fn render_mouse(frame: &mut Frame, app: &App, area: Rect) {
    render_sheet(
        frame,
        app,
        area,
        " Help · mouse ",
        (84, 82),
        SheetStyle::Roomy,
        mouse_help_groups(app),
    );
}

/// How each row of a cheat-sheet is laid out.
#[derive(Clone, Copy, PartialEq, Eq)]
enum SheetStyle {
    /// One line per row — a right-aligned key column then a short label. Used by the
    /// keybindings sheet, whose right-hand labels are short and always fit.
    Compact,
    /// Each item stacked and spaced — the gesture label bold on its own line, the
    /// description word-wrapped and indented on the line(s) below, with a blank line
    /// between items. Used by the mouse sheet, whose descriptions are full sentences.
    Roomy,
}

/// Left indent of a Roomy gesture label; its description sits two cells further in.
const LABEL_INDENT: usize = 2;
const DESC_INDENT: usize = 4;
/// Gap kept between the two columns so wrapped text never collides across the seam.
const COL_GUTTER: usize = 2;

/// Shared cheat-sheet popup. Two columns when there's room (the whole list fits without
/// scrolling on most terminals); on narrow grids (small terminals, or text zoom shrinking
/// the virtual grid) it goes near-full-screen and single-column, and the wheel / arrow
/// keys scroll it (`bridges.help_scroll`) so every row stays reachable.
fn render_sheet(
    frame: &mut Frame,
    app: &App,
    area: Rect,
    title: &str,
    (pct_w, pct_h): (u16, u16),
    style: SheetStyle,
    groups: Vec<(String, Vec<(String, String)>)>,
) {
    // Two ~38-col columns need ~76 usable columns; below that, one column reads better
    // than two crushed ones, and a small screen deserves the whole screen.
    let narrow = area.width < 80;
    let popup = if narrow {
        centered(area, 96, 96)
    } else {
        centered(area, pct_w, pct_h)
    };
    crate::ui::render_modal_background(frame, popup);

    let block = Block::default()
        .title(title.to_owned())
        .borders(Borders::ALL)
        .border_style(crate::ui::popup_style(R::BorderFocused))
        .style(crate::ui::popup_style(R::TextPrimary));
    let inner = block.inner(popup);

    // Column rects first: wrapping needs the real column width before lines are built.
    let two_col = !narrow;
    let rects: Vec<Rect> = if two_col {
        Layout::horizontal([Constraint::Percentage(50), Constraint::Percentage(50)])
            .split(inner)
            .to_vec()
    } else {
        vec![inner]
    };
    // Wrap to the narrower column, minus a gutter so the two columns never touch.
    let gutter = if two_col { COL_GUTTER } else { 0 };
    let text_w = rects
        .iter()
        .map(|r| usize::from(r.width))
        .min()
        .unwrap_or(0)
        .saturating_sub(gutter);

    // Build one line-block per group (pre-wrapped, so `len` below counts real rows and the
    // existing scroll math keeps working), then place whole groups into columns.
    let blocks: Vec<Vec<Line<'static>>> = groups
        .into_iter()
        .map(|(gtitle, rows)| build_group(style, &gtitle, &rows, text_w))
        .collect();
    let columns: Vec<Vec<Line<'static>>> = if two_col {
        let (left, right) = split_blocks(blocks);
        vec![left, right]
    } else {
        vec![blocks.into_iter().flatten().collect()]
    };

    let len = columns.iter().map(Vec::len).max().unwrap_or(0);
    let offset = app.bridges.help_scroll.view(inner.height, len) as u16;

    // A scroll hint on the bottom border when rows continue below the fold.
    let more = len > usize::from(inner.height) + usize::from(offset);
    let block = if more {
        block.title_bottom(
            Line::from(" ↓ scroll ")
                .right_aligned()
                .style(crate::ui::popup_style(R::TextMuted)),
        )
    } else {
        block
    };
    frame.render_widget(block, popup);

    for (lines, rect) in columns.into_iter().zip(rects) {
        frame.render_widget(
            Paragraph::new(lines)
                .style(crate::ui::popup_style(R::TextPrimary))
                .scroll((offset, 0)),
            rect,
        );
    }
    crate::ui::seal_popup_background(frame, app, popup);
    crate::ui::mark_art_rows_for_popup(frame, app, popup);
}

/// Build the lines for one cheat-sheet group, wrapped to `text_w` display cells. The header
/// is always a bold group title; the row layout follows `style`.
fn build_group(
    style: SheetStyle,
    title: &str,
    rows: &[(String, String)],
    text_w: usize,
) -> Vec<Line<'static>> {
    let mut lines: Vec<Line> = Vec::new();
    lines.push(Line::from(Span::styled(
        title.to_owned(),
        crate::ui::popup_style(R::HelpGroup).add_modifier(Modifier::BOLD),
    )));

    match style {
        SheetStyle::Compact => {
            for (key, label) in rows {
                lines.push(Line::from(vec![
                    Span::styled(format!("{key:>8}  "), crate::ui::popup_style(R::HelpKey)),
                    Span::styled(label.to_owned(), crate::ui::popup_style(R::HelpAction)),
                ]));
            }
            // A little padding after each group so the sections breathe.
            lines.push(Line::from(""));
        }
        SheetStyle::Roomy => {
            let key_style = crate::ui::popup_style(R::HelpKey).add_modifier(Modifier::BOLD);
            let desc_style = crate::ui::popup_style(R::HelpAction);
            // A blank line under the header, then each item stacked and spaced.
            lines.push(Line::from(""));
            for (label, desc) in rows {
                // Gesture label on its own line; wrap it too on the rare over-long label,
                // hanging the continuation two cells past the label indent.
                let label_w = text_w.saturating_sub(LABEL_INDENT);
                for (i, seg) in crate::ui::text::wrap_to_width(label, label_w)
                    .into_iter()
                    .enumerate()
                {
                    let indent = if i == 0 {
                        LABEL_INDENT
                    } else {
                        LABEL_INDENT + 2
                    };
                    lines.push(Line::from(Span::styled(
                        format!("{}{seg}", " ".repeat(indent)),
                        key_style,
                    )));
                }
                // Description word-wrapped and indented under the label.
                let desc_w = text_w.saturating_sub(DESC_INDENT);
                for seg in crate::ui::text::wrap_to_width(desc, desc_w) {
                    lines.push(Line::from(Span::styled(
                        format!("{}{seg}", " ".repeat(DESC_INDENT)),
                        desc_style,
                    )));
                }
                // One blank line between items.
                lines.push(Line::from(""));
            }
        }
    }
    lines
}

/// Place whole group-blocks into two columns, choosing the boundary that best balances the
/// two columns' heights (whole groups stay intact). Mirrors `settings.rs::render_keys`.
fn split_blocks(blocks: Vec<Vec<Line<'static>>>) -> (Vec<Line<'static>>, Vec<Line<'static>>) {
    let heights: Vec<usize> = blocks.iter().map(Vec::len).collect();
    let total: usize = heights.iter().sum();
    let n = heights.len();

    // `best_k` = how many leading groups go in the left column. Try 1..n so neither column
    // is empty; pick the split that minimizes the height difference.
    let mut best_k = 1usize;
    let mut best_diff = usize::MAX;
    let mut left_sum = 0usize;
    for k in 1..n {
        left_sum += heights[k - 1];
        let diff = left_sum.abs_diff(total - left_sum);
        if diff < best_diff {
            best_diff = diff;
            best_k = k;
        }
    }

    let mut left: Vec<Line> = Vec::new();
    let mut right: Vec<Line> = Vec::new();
    for (i, block) in blocks.into_iter().enumerate() {
        if i < best_k {
            left.extend(block);
        } else {
            right.extend(block);
        }
    }
    (left, right)
}

/// The keymap currently visible to the user. While Settings is open, its draft is the source of
/// truth so both cheat-sheets update immediately after capture, before the user saves or closes.
fn visible_keymap(app: &App) -> &KeyMap {
    app.settings
        .as_deref()
        .map_or(&app.keymap, |settings| &settings.keymap)
}

fn help_groups(app: &App) -> Vec<(String, Vec<(String, String)>)> {
    let keymap = visible_keymap(app);
    let mut out = Vec::new();
    for (ctx, actions) in keymap::groups() {
        let mut rows: Vec<(String, String)> = actions
            .iter()
            .copied()
            .map(|action| {
                let key = keymap
                    .chord(ctx, action)
                    .map_or_else(|| "—".to_owned(), keymap::format_chord);
                (key, action.human_label_for(ctx).to_owned())
            })
            .collect();
        // The text-input / results groups submit on Enter directly in their key handlers
        // (not via a keymap binding), so list that as a fixed row at the top of the group.
        if matches!(
            ctx,
            KeyContext::SearchInput | KeyContext::SearchResults | KeyContext::AiInput
        ) {
            rows.insert(0, fixed_enter_row(Action::Confirm.human_label_for(ctx)));
        }
        if ctx == KeyContext::LocalDeck {
            rows.push(fixed_help_row("F8", "Show scan errors"));
        }
        out.push((ctx.title().to_owned(), rows));
    }
    if app.mode == Mode::Search && app.active_search_surface() == ActiveSearchSurface::Local {
        out.push((
            "Local Find".to_owned(),
            vec![
                fixed_help_row("Enter", "Search / open / play"),
                fixed_help_row("Tab", "Next scope / focus"),
                fixed_help_row("Shift+Tab", "Previous focus"),
                fixed_help_row("/", "Refine scope and sort"),
                fixed_help_row("a / \\", "Add selected"),
                fixed_help_row("P", "Play selected"),
                fixed_help_row("A", "Add all results"),
                fixed_help_row("s", "Shuffle all results"),
                fixed_help_row("Esc", "Back one level"),
                fixed_help_row("q", "Close Find"),
            ],
        ));
    }
    out
}

fn fixed_help_row(key: &str, label: &str) -> (String, String) {
    (key.to_owned(), label.to_owned())
}

fn fixed_enter_row(label: &str) -> (String, String) {
    ("Enter".to_owned(), label.to_owned())
}

fn mouse_help_groups(app: &App) -> Vec<(String, Vec<(String, String)>)> {
    let context_menu_key = visible_keymap(app)
        .chord(KeyContext::Global, Action::OpenContextMenu)
        .map_or_else(|| "—".to_owned(), keymap::format_chord);
    let context_menu_fallback = (
        format!(
            "{} · {context_menu_key}",
            "Open context menu"
        ),
        "Open the selected row's actions without right click. The shortcut shown here updates immediately from Settings › Keys."
        .to_owned(),
    );
    vec![
        (
            "Common".to_owned(),
            vec![
                mouse_row(
                    "Left click nav",
                    "Switch Player, Search, Library, Settings, DJAI.",
                ),
                mouse_row("Footer ?", "Open the keybinding cheat-sheet."),
                mouse_row(
                    "Footer mouse",
                    "Open this mouse cheat-sheet; no keyboard shortcut is bound.",
                ),
                mouse_row(
                    "Footer ▼/▲",
                    "Collapse or expand the docked player bar on non-Player screens (Bottom bar layout).",
                ),
                mouse_row(
                    "Wheel / scrollbar",
                    "Scroll the visible list; on Player volume, wheel changes volume.",
                ),
                mouse_row(
                    "Ctrl + wheel",
                    "Zoom the text like a browser (also Ctrl+-/=; kitty, Windows Terminal, …).",
                ),
                mouse_row(
                    "Picker row click",
                    "In the add-to-playlist popup, add the pending song(s) to that playlist.",
                ),
                mouse_row(
                    "Right click / double",
                    "On supported rows, right click opens actions and right double-click activates quickly; customize each surface in Settings › Keys.",
                ),
                context_menu_fallback,
                mouse_row(
                    "Terminal-owned menu",
                    "If the host terminal consumes right click, the TUI cannot intercept it. Disable/rebind that terminal action or use the keyboard fallback shown above.",
                ),
            ],
        ),
        (
            "Player".to_owned(),
            vec![
                mouse_row(
                    "Transport",
                    "Click previous, play/pause, next, volume -/+. ",
                ),
                mouse_row("Seek bar", "Click a position to seek there."),
                mouse_row(
                    "Lyric line",
                    "Click a visible lyric line to seek to its synced position.",
                ),
                mouse_row(
                    "Lyrics [±]",
                    "Click the collapsed handle to reopen the lyric-sync controls for 3 seconds.",
                ),
                mouse_row(
                    "Lyrics −/+",
                    "Click − to show lyrics 0.1s earlier or + to show them 0.1s later.",
                ),
                mouse_row("Queue count", "Click N/M to open the queue window."),
                mouse_row(
                    "Rating / menus",
                    "Click heart/thumb, shuffle, repeat, EQ, or streaming status labels.",
                ),
            ],
        ),
        (
            "Queue window".to_owned(),
            vec![
                mouse_row(
                    "Left click row",
                    "Select a row and start a drag range there.",
                ),
                mouse_row("Double click row", "Jump playback to that queue entry."),
                mouse_row("Drag rows", "Extend the selected queue range."),
                mouse_row(
                    "Right click row",
                    "Open actions for the selected queue row or range (play from here, remove).",
                ),
                mouse_row("Click x", "Remove that one queue entry."),
                mouse_row("Outside click", "Close the queue window."),
            ],
        ),
        (
            "Search".to_owned(),
            vec![
                mouse_row("Search box", "Click to focus typing."),
                mouse_row(
                    "Source chip",
                    "Open the search-source menu; click a menu row to choose it.",
                ),
                mouse_row("Search button", "Submit the current query."),
                mouse_row(
                    "Filter button",
                    "Open the results-filter popup (keyboard: `/`).",
                ),
                mouse_row(
                    "Result click",
                    "Single-click selects; double-click plays now.",
                ),
                mouse_row(
                    "Drag rows",
                    "Select a range of results for play, enqueue, playlist, or download actions.",
                ),
                multi_click_row(),
                mouse_row(
                    "Result right click",
                    "Open actions for that result or the selected rows (play, enqueue, favorite, playlist, download).",
                ),
            ],
        ),
        (
            "Library".to_owned(),
            vec![
                mouse_row(
                    "Tab click",
                    "Switch All, Favorites, History, Radio, Downloads, Playlists.",
                ),
                mouse_row(
                    "Row click",
                    "Single-click selects; double-click plays now (opens a playlist).",
                ),
                mouse_row(
                    "Row right click",
                    "Open actions for that song, playlist, or selected range.",
                ),
                mouse_row(
                    "Drag rows",
                    "Select a range for play, enqueue, or delete actions.",
                ),
                multi_click_row(),
                mouse_row(
                    "Click x",
                    "Remove/unfavorite/forget/download-delete by the active tab.",
                ),
                mouse_row(
                    "Breadcrumb click",
                    "Inside a playlist, go back to the playlist list.",
                ),
            ],
        ),
        (
            "Local Deck".to_owned(),
            vec![
                mouse_row(
                    "Row right click",
                    "Open the safe actions available for that local row.",
                ),
                mouse_row(
                    "Row right double-click",
                    "Activate that local row by default; customize it in Settings › Keys.",
                ),
            ],
        ),
        (
            "Settings".to_owned(),
            vec![
                mouse_row("Tab click", "Switch Settings sections."),
                mouse_row(
                    "Field row",
                    "Click a row or value to focus/activate it; Keys includes safe mouse presets.",
                ),
                mouse_row(
                    "Checkbox / arrows",
                    "Toggle booleans or step select/slider values.",
                ),
                mouse_row(
                    "Confirm buttons",
                    "Click Delete/Cancel or Save/Cancel in confirmation popups.",
                ),
            ],
        ),
        (
            "DJAI".to_owned(),
            vec![
                mouse_row(
                    "Suggestions wheel",
                    "Wheel or drag the scrollbar when suggestions overflow.",
                ),
                mouse_row(
                    "Footer",
                    "Use the same keybinding and mouse cheat-sheet buttons.",
                ),
            ],
        ),
        (
            "Popups".to_owned(),
            vec![
                mouse_row(
                    "Dropdown row",
                    "Click a row to select it; click elsewhere to close.",
                ),
                mouse_row(
                    "Filter popup",
                    "Click selects; double-click plays; right-click opens actions; wheel scrolls.",
                ),
                mouse_row(
                    "Help/About",
                    "Click anywhere outside special links to dismiss.",
                ),
            ],
        ),
    ]
}

fn mouse_row(action: &str, description: &str) -> (String, String) {
    (action.to_owned(), description.to_owned())
}

/// The Ctrl/Cmd+click multi-select row, shared by the Search and Library groups. The
/// modifier label is Ctrl (the app accepts Cmd too).
fn multi_click_row() -> (String, String) {
    let modk = "Ctrl";
    (
        format!("{modk} + click"),
        "Toggle single rows in/out of the selection (pick several non-adjacent rows).".to_owned(),
    )
}

/// A rect centered in `area`, sized to the given width/height percentages.
fn centered(area: Rect, pct_w: u16, pct_h: u16) -> Rect {
    let w = area.width * pct_w / 100;
    let h = area.height * pct_h / 100;
    Rect {
        x: area.x + area.width.saturating_sub(w) / 2,
        y: area.y + area.height.saturating_sub(h) / 2,
        width: w,
        height: h,
    }
}

#[cfg(test)]
mod tests;
