//! Status-line segment assembly: builds the transport status line as `(target, text)`
//! parts, one helper per control cluster (queue position, rating, shuffle/repeat or the
//! live-radio transport, EQ, streaming mode, download tag). Split from `control_box.rs`
//! so each control reads on its own; the push order is the render order and must not
//! change — every later segment's hit rect depends on it.

use std::borrow::Cow;
use std::time::Instant;

use super::StatusLineParts;
use super::status_glyphs::*;
use crate::app::{App, DownloadState, MouseTarget};
use crate::keymap::Action;

pub(super) fn status_line_parts_reusing(
    app: &App,
    gap: &'static str,
    minimal: bool,
    animated: bool,
    mut parts: StatusLineParts,
) -> StatusLineParts {
    parts.clear();
    // A braille throbber leads the line when the spinner animation is on (no-op otherwise). It's a
    // plain label, so `render_segments` keeps every later hit rect aligned to its rendered text.
    if animated && let Some(spin) = crate::ui::anim::spinner_prefix(app) {
        parts.push((None, Cow::Owned(format!("{spin} "))));
    }
    push_playback_state(&mut parts, app, minimal);
    push_queue_position(&mut parts, app, gap);
    push_rating(&mut parts, app, gap);
    push_why_djai(&mut parts, app, gap);
    // Shuffle and repeat are both always shown as click toggles, and every state of each keeps
    // one display width, so the line's layout never shifts as they toggle or appear. Each
    // carries its media glyph — `<key>:🔀` shuffle, `<key>:🔁`/`<key>:🔂` repeat — or a padded cross when
    // off.
    // On a live radio stream the same two slots (and the same actions/keys behind them)
    // read as the live transport instead: `LIVE:` sync verdict, `SYNC:` re-sync.
    if app.current_is_radio_stream() {
        push_live_transport(&mut parts, app, gap);
    } else {
        push_shuffle_repeat(&mut parts, app, gap);
    }
    if !minimal && (app.playback.speed - 1.0).abs() > f64::EPSILON {
        parts.push((None, Cow::Owned(format!("{gap}{:.1}x", app.playback.speed))));
    }
    if !minimal && let Some(fade) = app.crossfade_chip() {
        parts.push((None, Cow::Owned(format!("{gap}xfade {fade}"))));
    }
    push_eq(&mut parts, app, gap);
    // Faux VU bars trail the EQ label when the EQ-bars animation is on (no-op otherwise).
    if !minimal
        && animated
        && let Some(mut bars) = crate::ui::anim::eq_bars(app)
    {
        // `eq_bars` already owns this frame's five-glyph buffer. Prefix the separator in
        // place instead of formatting it into a second allocation and immediately dropping
        // the original. This keeps the single label segment (and therefore its exact cells)
        // unchanged.
        bars.insert_str(0, gap);
        parts.push((None, Cow::Owned(bars)));
    }
    push_streaming_mode(&mut parts, app, gap);
    push_taste_counts(&mut parts, app, gap, minimal);
    push_download_tag(&mut parts, app, gap, minimal);
    push_chapter_tag(&mut parts, app, gap, minimal);
    push_sleep_timer(&mut parts, app, gap, minimal);
    push_ab_loop_tag(&mut parts, app, gap, minimal);

    parts
}

/// Per-track provenance for the current queue item. The compact chip is deliberately ASCII:
/// ambiguous-width symbols would move every click target that follows it on CJK terminals.
fn push_why_djai(parts: &mut StatusLineParts, app: &App, gap: &'static str) {
    let Some(song) = app.queue.current() else {
        return;
    };
    if app.why_djai_for(&song.video_id).is_none() {
        return;
    }

    parts.push((None, Cow::Borrowed(gap)));
    parts.push((
        Some(MouseTarget::Global(Action::WhyAi)),
        Cow::Borrowed("WHY?"),
    ));
}

/// The playback state (`▸ playing` / `‖ paused`), shrunk to its one-cell glyph in the
/// minimal tier.
fn push_playback_state(parts: &mut StatusLineParts, app: &App, minimal: bool) {
    // EAW-neutral glyphs (one cell everywhere) — the ⏸/▶ media emoji widen to two
    // cells on some terminals, which drifts every later segment's hit rect
    // off its rendered text and makes `R:`/`EQ:` unclickable. See `render_controls`.
    // Nothing loaded is its own state: "playing" beside "Nothing playing" contradicted
    // the title line. `■` is one cell and in the console font, like `▸`/`‖`.
    let idle = app.queue.current().is_none();
    let state = match (minimal, app.playback.paused) {
        (true, _) if idle => "■",
        (false, _) if idle => "■ stopped",
        (true, true) => "‖",
        (true, false) => "▸",
        (false, true) => "‖ paused",
        (false, false) => "▸ playing",
    };
    parts.push((None, Cow::Borrowed(state)));
}

/// The `pos/len` queue position, shown while the queue is non-empty.
fn push_queue_position(parts: &mut StatusLineParts, app: &App, gap: &'static str) {
    if !app.queue.is_empty() {
        let (pos, _) = app.queue.position();
        // Clickable (opens the queue window) but styled exactly like the labels around it,
        // so the line looks unchanged — same as the shuffle/repeat toggles next to it.
        parts.push((None, Cow::Borrowed(gap)));
        let text = format!("{pos}/{}", app.queue.len());
        parts.push((Some(MouseTarget::QueuePos), Cow::Owned(text)));
    }
}

/// The current track's rating: one tri-state glyph (🤔/👍/👎) that replaces the old separate
/// ♥ favorite + ✗ dislike columns. Same `PlayerLabel` style and 4-space gap as the toggles next
/// to it; click and the `f` key hit the same Action, so it mirrors the keyboard exactly.
fn push_rating(parts: &mut StatusLineParts, app: &App, gap: &'static str) {
    if let Some(cur) = app.queue.current() {
        let liked = app.library.is_favorite(&cur.video_id);
        let disliked = app.signals.is_disliked(&cur.video_id);
        parts.push((None, Cow::Borrowed(gap)));
        parts.push((
            Some(MouseTarget::Player(Action::CycleRating)),
            Cow::Borrowed(rating_glyph(liked, disliked)),
        ));
    }
}

/// The live-radio transport occupying the shuffle/repeat slots (and the same actions/keys):
/// `LIVE:` sync verdict, `SYNC:` re-sync, and the `ID?` identify card.
fn push_live_transport(parts: &mut StatusLineParts, app: &App, gap: &'static str) {
    parts.push((None, Cow::Borrowed(gap)));
    let live = format!("LIVE:{}", live_sync_glyph(app.radio_live_synced()));
    parts.push((
        Some(MouseTarget::Player(Action::ToggleShuffle)),
        Cow::Owned(live),
    ));
    parts.push((None, Cow::Borrowed(gap)));
    let resync = format!("SYNC:{}", resync_glyph());
    parts.push((
        Some(MouseTarget::Player(Action::CycleRepeat)),
        Cow::Owned(resync),
    ));
    // The "what's playing" card — now ICY-metadata-backed, so always offered on a live
    // radio stream, DJAI or not. A text label, not a glyph: EAW-ambiguous symbols
    // (♪ …) render wide on some CJK terminals and would drift every later hit rect.
    parts.push((None, Cow::Borrowed(gap)));
    parts.push((
        Some(MouseTarget::Player(Action::IdentifyNowPlaying)),
        Cow::Borrowed("ID?"),
    ));
}

/// The shuffle and repeat click toggles (the non-radio form of the two transport slots).
fn push_shuffle_repeat(parts: &mut StatusLineParts, app: &App, gap: &'static str) {
    parts.push((None, Cow::Borrowed(gap)));
    let shuffle = format!(
        "{}:{}",
        player_action_key_label(app, Action::ToggleShuffle),
        shuffle_glyph(app.queue.shuffle)
    );
    parts.push((
        Some(MouseTarget::Player(Action::ToggleShuffle)),
        Cow::Owned(shuffle),
    ));
    parts.push((None, Cow::Borrowed(gap)));
    let repeat = format!(
        "{}:{}",
        player_action_key_label(app, Action::CycleRepeat),
        repeat_glyph(app.queue.repeat)
    );
    parts.push((
        Some(MouseTarget::Player(Action::CycleRepeat)),
        Cow::Owned(repeat),
    ));
}

/// The `EQ:` preset label — a click target that opens the EQ menu.
fn push_eq(parts: &mut StatusLineParts, app: &App, gap: &'static str) {
    parts.push((None, Cow::Borrowed(gap)));
    let eq = format!("EQ:{}", app.audio.preset.label());
    parts.push((Some(MouseTarget::EqMenu), Cow::Owned(eq)));
}

/// The streaming-autoplay mode label while a station is active — or, in Local Deck, the
/// `off(saved:on)` form that keeps the suppressed preference visible.
fn push_streaming_mode(parts: &mut StatusLineParts, app: &App, gap: &'static str) {
    if app.streaming_active() {
        // Show the station's mode (Focused/Balanced/Discovery) as a click target that opens the
        // mode dropdown — same affordance as the `EQ:` label next to it.
        parts.push((None, Cow::Borrowed(gap)));
        let streaming = format!(
            "streaming:{}",
            app.config.streaming.mode.label().to_lowercase()
        );
        parts.push((Some(MouseTarget::StreamingMenu), Cow::Owned(streaming)));
    } else if app.local_dedicated_mode && app.autoplay_streaming {
        // Local Deck suppresses the effective online top-up without rewriting the user's normal
        // preference. Keep that distinction visible instead of making the control disappear and
        // leaving a saved `On` setting looking like it was lost.
        parts.push((None, Cow::Borrowed(gap)));
        parts.push((
            Some(MouseTarget::StreamingMenu),
            Cow::Borrowed("streaming:off(saved:on)"),
        ));
    }
}

fn push_taste_counts(parts: &mut StatusLineParts, app: &App, gap: &'static str, minimal: bool) {
    let counts = app.streaming.taste.counts();
    if !app.streaming_active() || (minimal && counts.is_empty()) {
        return;
    }
    parts.push((None, Cow::Borrowed(gap)));
    let text = format!("banned {} · seeds {}", counts.banned, counts.seeds);
    parts.push((Some(MouseTarget::StationCard), Cow::Owned(text)));
}

/// Download indicator for the current track, if one is in flight or finished. While one is
/// actually running and the activity animation is on, a spinner stands in for the `⬇` so
/// live progress reads as motion (same single cell, so the line never shifts).
fn push_download_tag(parts: &mut StatusLineParts, app: &App, gap: &'static str, minimal: bool) {
    if !minimal
        && let Some(s) = app.queue.current()
        && let Some(state) = app.downloads.active.get(&s.video_id)
    {
        let tag = match state {
            DownloadState::Running(p) => {
                let head = crate::ui::anim::download_spinner(app).unwrap_or("⬇");
                format!("{head} {p}%")
            }
            DownloadState::Done => "⬇ ✓".to_owned(),
            DownloadState::Failed => "⬇ ✗".to_owned(),
        };
        parts.push((None, Cow::Owned(format!("{gap}{tag}"))));
    }
}

/// The current chapter's title while a chaptered track plays. Informational only — a plain
/// label so it never shifts later hit rects; the width cap keeps a verbose chapter name
/// from crowding out the clickable toggles on narrow terminals.
fn push_chapter_tag(parts: &mut StatusLineParts, app: &App, gap: &'static str, minimal: bool) {
    if minimal {
        return;
    }
    let Some(name) = app.current_chapter_name() else {
        return;
    };
    let name = crate::ui::text::ellipsize_owned_to_width(name.to_owned(), 24);
    parts.push((None, Cow::Owned(format!("{gap}· {name}"))));
}

/// The sleep-timer countdown while a timer is armed. Plain text (no ambiguous-width
/// symbols).
fn push_sleep_timer(parts: &mut StatusLineParts, app: &App, gap: &'static str, minimal: bool) {
    if minimal {
        return;
    }
    let Some(timer) = app.sleep.timer else {
        return;
    };
    let Some(remaining) = timer.remaining_secs(Instant::now()) else {
        return;
    };
    let label = format!("⏾ {}:{:02}", remaining / 60, remaining % 60);
    parts.push((None, Cow::Owned(format!("{gap}{label}"))));
}

/// Active A–B loop indicator in the docked status line (`A 1:12–…` or `A-B 1:12–1:48`).
fn push_ab_loop_tag(parts: &mut StatusLineParts, app: &App, gap: &'static str, minimal: bool) {
    if minimal {
        return;
    }
    let label = match app.ab_loop() {
        yututui_core::ab_loop::AbLoopState::Off => return,
        yututui_core::ab_loop::AbLoopState::PointA { a_secs } => {
            let a = crate::util::format::time(a_secs);
            format!("A {a}–…")
        }
        yututui_core::ab_loop::AbLoopState::Active { a_secs, b_secs } => {
            let a = crate::util::format::time(a_secs);
            let b = crate::util::format::time(b_secs);
            format!("A-B {a}–{b}")
        }
    };
    parts.push((None, Cow::Owned(format!("{gap}{label}"))));
}

/// Seekbar timestamp label, enriched during an active mouse scrub with a signed seek delta
/// (`+0:15` / `-0:22`) and the destination chapter name whenever they fit inside `width`.
pub(super) fn seekbar_label(app: &App, preview: Option<f64>, width: u16) -> String {
    let Some(target) = preview else {
        return crate::util::format::seekbar_label(app.playback.time_pos, app.playback.duration);
    };
    let mut label = crate::util::format::seekbar_label(Some(target), app.playback.duration);
    let budget = usize::from(width.saturating_sub(2));
    if let Some(current) = app.playback.time_pos {
        let delta_secs = (target - current).round() as i64;
        if delta_secs != 0 {
            let sign = if delta_secs > 0 { '+' } else { '-' };
            let delta = format!(
                " ({sign}{})",
                crate::util::format::time(delta_secs.unsigned_abs() as f64)
            );
            if unicode_width::UnicodeWidthStr::width(label.as_str())
                + unicode_width::UnicodeWidthStr::width(delta.as_str())
                <= budget
            {
                label.push_str(&delta);
            }
        }
    }
    if let Some(chapter) = app.chapter_name_at(target) {
        let used = unicode_width::UnicodeWidthStr::width(label.as_str());
        let sep = " · ";
        let sep_w = unicode_width::UnicodeWidthStr::width(sep);
        if used + sep_w + 3 <= budget {
            let rem = budget - used - sep_w;
            label.push_str(sep);
            label.push_str(&crate::ui::text::truncate_to_width(chapter, rem));
        }
    }
    label
}

/// Subtle warning-tinted SponsorBlock non-music spans drawn onto blank seekbar cells so
/// skipped segments are visible at a glance without obscuring the timestamp or chapter ticks.
pub(super) fn render_sponsorblock_ticks(
    frame: &mut ratatui::Frame,
    app: &App,
    area: ratatui::layout::Rect,
    label_width: u16,
) {
    if app.current_is_radio_stream() || area.width < 2 || area.height == 0 {
        return;
    }
    let Some(duration) = app.playback.duration.filter(|d| d.is_finite() && *d > 0.0) else {
        return;
    };
    let segments = app.sponsorblock_segments();
    if segments.is_empty() {
        return;
    }
    // Match `Gauge`'s centered label placement so internal label spaces stay untouched.
    let clamped_label_w = area.width.min(label_width);
    let label_start = area.x + (area.width - clamped_label_w) / 2;
    let label_end = label_start.saturating_add(clamped_label_w);
    let warning = crate::theme::color(crate::theme::ThemeRole::Warning);
    let max_x = area.right().saturating_sub(1);
    let span_w = f64::from(area.width.saturating_sub(1));
    let buf = frame.buffer_mut();
    for segment in segments {
        let r0 = (segment.start / duration).clamp(0.0, 1.0);
        let r1 = (segment.end / duration).clamp(0.0, 1.0);
        if r1 <= r0 {
            continue;
        }
        let x0 = area
            .x
            .saturating_add((span_w * r0).round() as u16)
            .min(max_x);
        let x1 = area
            .x
            .saturating_add((span_w * r1).round() as u16)
            .min(max_x);
        for x in x0..=x1 {
            if x >= label_start && x < label_end {
                continue;
            }
            if let Some(cell) = buf.cell_mut((x, area.y))
                && cell.symbol() == " "
            {
                cell.set_char('▒').set_fg(warning);
            }
        }
    }
}

/// Accent-colored A–B loop markers drawn on the seekbar without obscuring the centered label.
pub(super) fn render_ab_loop_markers(
    frame: &mut ratatui::Frame,
    app: &App,
    area: ratatui::layout::Rect,
    label_width: u16,
) {
    use yututui_core::ab_loop::AbLoopState;

    if app.current_is_radio_stream() || area.width < 2 || area.height == 0 {
        return;
    }
    let Some(duration) = app.playback.duration.filter(|d| d.is_finite() && *d > 0.0) else {
        return;
    };
    let state = app.ab_loop();
    if !state.is_set() {
        return;
    }

    let clamped_label_w = area.width.min(label_width);
    let label_start = area.x + (area.width - clamped_label_w) / 2;
    let label_end = label_start.saturating_add(clamped_label_w);
    let in_label = |x: u16| x >= label_start && x < label_end;

    let accent = crate::theme::color(crate::theme::ThemeRole::Accent);
    let marker_style = ratatui::style::Style::default()
        .fg(accent)
        .add_modifier(ratatui::style::Modifier::BOLD);
    let max_x = area.right().saturating_sub(1);
    let span_w = f64::from(area.width.saturating_sub(1));
    let x_for = |secs: f64| {
        let ratio = (secs / duration).clamp(0.0, 1.0);
        area.x
            .saturating_add((span_w * ratio).round() as u16)
            .min(max_x)
    };

    let buf = frame.buffer_mut();
    match state {
        AbLoopState::Off => {}
        AbLoopState::PointA { a_secs } => {
            let x_a = x_for(a_secs);
            if !in_label(x_a)
                && let Some(cell) = buf.cell_mut((x_a, area.y))
            {
                cell.set_char('A').set_style(marker_style);
            }
        }
        AbLoopState::Active { a_secs, b_secs } => {
            let x_a = x_for(a_secs);
            let x_b = x_for(b_secs);
            let span_ch = '═';
            for x in x_a.saturating_add(1)..x_b {
                if !in_label(x)
                    && let Some(cell) = buf.cell_mut((x, area.y))
                    && cell.symbol() == " "
                {
                    cell.set_char(span_ch).set_fg(accent);
                }
            }
            if !in_label(x_a)
                && let Some(cell) = buf.cell_mut((x_a, area.y))
            {
                cell.set_char('[').set_style(marker_style);
            }
            if !in_label(x_b)
                && let Some(cell) = buf.cell_mut((x_b, area.y))
            {
                cell.set_char(']').set_style(marker_style);
            }
        }
    }
}

/// Chapter-boundary ticks drawn on top of the seekbar gauge so long-form tracks read
/// at a glance. Informational only: drawn directly on the buffer, never part of the
/// clickable gauge. Lives here so the pinned control_box.rs stays under its size cap.
pub(super) fn render_chapter_ticks(
    frame: &mut ratatui::Frame,
    app: &App,
    area: ratatui::layout::Rect,
) {
    if app.current_is_radio_stream()
        || app.loaded_chapters().is_empty()
        || !app.playback.duration.is_some_and(|duration| duration > 0.0)
    {
        return;
    }
    let duration = app.playback.duration.expect("checked above");
    let tick_style = ratatui::style::Style::default()
        .fg(crate::theme::color(crate::theme::ThemeRole::GaugeEmpty))
        .bg(crate::theme::color(crate::theme::ThemeRole::GaugeFilled))
        .add_modifier(ratatui::style::Modifier::BOLD);
    for chapter in app.loaded_chapters() {
        let chapter_ratio = (chapter.start_secs / duration).clamp(0.0, 1.0);
        // The first/last boundaries sit under the gauge ends — no tick needed there.
        if chapter_ratio <= 0.0 || chapter_ratio >= 1.0 {
            continue;
        }
        let x = area
            .x
            .saturating_add(((area.width.saturating_sub(1)) as f64 * chapter_ratio).round() as u16);
        if let Some(cell) = frame.buffer_mut().cell_mut((x, area.y)) {
            cell.set_char('│').set_style(tick_style);
        }
    }
}
