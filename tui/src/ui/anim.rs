//! UI animations. Every effect is always on; the per-frame clock in the main loop only runs
//! while something visible can animate (see `App::animation_active`).
//!
//! Three families:
//! * **Element-level** — restyle existing widgets in place (title shimmer, beating heart,
//!   breathing border, control pulse, seekbar comet, status-line spinner / EQ bars, lyrics glow,
//!   selection breathing, blinking carets, activity dots). These return a tweaked
//!   `Style`/`Line`/`String` or draw a small overlay.
//! * **One-shots** — event feedback armed centrally by `App::detect_fx` (title intro on a track
//!   change, status typewriter, volume flash, like burst, seek ripple, tab pop, popup fade-in). Each reads its start frame from [`App::fx`](crate::app::FxState) and its
//!   window from [`fx_window`]; the window is defined in wall-clock ms and converted through
//!   [`App::anim_ms_frames`].
//! * **Overlay** — the About card's sparkles and brand gradient.
//!
//! All phase comes from [`App::anim_frame`] (a frame counter frozen while paused, except while a
//! one-shot keeps the clock briefly awake), so the effects are deterministic and resume cleanly.
//! Canvas/overlay glyphs are all display-width 1, so direct cell writes never drift the layout;
//! everything is plain single-cell glyphs.

use ratatui::Frame;
use ratatui::buffer::Buffer;
use ratatui::layout::{Alignment, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use crate::app::App;
use crate::theme::{self, ThemeRole as R};
use crate::ui::marquee::col_window;

pub use crate::ui::marquee::selected_marquee;

mod element_ext;

pub use element_ext::{border_chase_overlay, pause_flash_overlay};

/// One-shot effect windows, in wall-clock milliseconds. `App::detect_fx` arms the clock with
/// these; the matching render helpers here derive their progress from the same values, so
/// trigger and drawing can never disagree about an effect's length.
pub mod fx_window {
    /// Title letter-cascade on a track change.
    pub const TRACK_INTRO_MS: u64 = 800;
    /// Heart burst on a like.
    pub const LIKE_MS: u64 = 700;
    /// Volume gauge flash after a volume nudge.
    pub const VOLUME_MS: u64 = 750;
    /// Ripple at the seekbar head after a seek.
    pub const SEEK_MS: u64 = 350;
    /// Active-tab pop on a view/tab switch.
    pub const SWITCH_MS: u64 = 350;
    /// Popup fade-in materialize.
    pub const POPUP_MS: u64 = 160;
    /// Flash on a newly-current synced-lyric line.
    pub const LYRIC_MS: u64 = 450;
    /// Light wave across the transport controls after a play/pause toggle.
    pub const PAUSE_MS: u64 = 320;
    /// Typewriter speed for the status toast (display columns per second).
    pub const TOAST_COLS_PER_SEC: u64 = 70;

    /// The toast window for a message `cols` wide: type time plus a short glow tail, capped so
    /// a long message speeds up rather than lingering past the status TTL.
    pub fn toast_ms(cols: usize) -> u64 {
        (250 + cols as u64 * 1000 / TOAST_COLS_PER_SEC).min(1600)
    }
}

/// A smooth 0→1→0 pulse over `period` frames (0 at the ends, 1 at the middle).
fn wave(frame: u64, period: u64) -> f64 {
    let p = period.max(1);
    let t = (frame % p) as f64 / p as f64;
    0.5 - 0.5 * (std::f64::consts::TAU * t).cos()
}

/// Fast start, gentle landing — the house easing for one-shot motion.
fn ease_out_cubic(t: f64) -> f64 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

/// Linear progress (0..1) through a one-shot window `ms` long that started at frame `start`.
/// `None` before it starts or after it ends — every one-shot renderer keys off this, so an
/// expired effect costs one comparison and draws nothing.
fn fx_t(app: &App, start: Option<u64>, ms: u64) -> Option<f64> {
    let start = start?;
    let f = app.anim_frame();
    if f < start {
        return None; // stale slot from before a frame-counter context change
    }
    let len = app.anim_ms_frames(ms).max(1);
    let elapsed = f - start;
    if elapsed >= len {
        return None;
    }
    Some(elapsed as f64 / len as f64)
}

/// Deterministic per-cell scramble (splitmix64 finaliser) — used so rain columns / stars keep a
/// stable identity across frames without any RNG state.
fn hash32(x: u64) -> u32 {
    let mut z = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    ((z ^ (z >> 31)) & 0xFFFF_FFFF) as u32
}

/// Resolve any [`Color`] to RGB so two theme colours can be blended. Named/indexed colours fall
/// back to a neutral grey. The Noctalia palette is ANSI, so the table approximates a typical
/// terminal's colours for blending.
fn to_rgb(c: Color) -> (u8, u8, u8) {
    match c {
        Color::Rgb(r, g, b) => (r, g, b),
        Color::Black => (0, 0, 0),
        Color::Red => (205, 49, 49),
        Color::Green => (13, 188, 121),
        Color::Yellow => (229, 229, 16),
        Color::Blue => (36, 114, 200),
        Color::Magenta => (188, 63, 188),
        Color::Cyan => (17, 168, 205),
        Color::Gray => (118, 118, 118),
        Color::DarkGray => (84, 84, 84),
        Color::LightRed => (241, 76, 76),
        Color::LightGreen => (35, 209, 139),
        Color::LightYellow => (245, 245, 67),
        Color::LightBlue => (59, 142, 234),
        Color::LightMagenta => (214, 112, 214),
        Color::LightCyan => (41, 184, 219),
        Color::White => (229, 229, 229),
        _ => (160, 160, 160),
    }
}

/// Linear blend between two colours (`t` clamped to `0.0..=1.0`).
fn lerp_color(a: Color, b: Color, t: f64) -> Color {
    let t = t.clamp(0.0, 1.0);
    let (ar, ag, ab) = to_rgb(a);
    let (br, bg, bb) = to_rgb(b);
    let mix = |x: u8, y: u8| (f64::from(x) + (f64::from(y) - f64::from(x)) * t).round() as u8;
    Color::Rgb(mix(ar, br), mix(ag, bg), mix(ab, bb))
}

/// Write a single character into one back-buffer cell (no-op if out of bounds). `set_style`
/// patches, so a fg-only style leaves the existing background intact.
fn put_char(buf: &mut Buffer, x: u16, y: u16, ch: char, style: Style) {
    if let Some(cell) = buf.cell_mut((x, y)) {
        cell.set_char(ch).set_style(style);
    }
}

const TITLE_SEPARATOR: &str = " — ";
const TITLE_LOOP_GAP: &str = "   •   ";

/// Visit the title body's visible characters without first composing an owned window. A
/// scrolling window walks two body+gap loops, matching `col_window`'s wrap allowance; `None`
/// visits the unabridged body used by a title that already fits.
fn for_each_title_window_char(
    title: &str,
    artist: &str,
    window: Option<(usize, usize)>,
    mut visit: impl FnMut(char),
) {
    let sources = [
        title,
        TITLE_SEPARATOR,
        artist,
        TITLE_LOOP_GAP,
        title,
        TITLE_SEPARATOR,
        artist,
        TITLE_LOOP_GAP,
    ];
    let source_count = if window.is_some() { sources.len() } else { 3 };
    let (start_col, width) = window.unwrap_or((0, usize::MAX));
    let mut col = 0usize;
    let mut taken = 0usize;
    for source in &sources[..source_count] {
        for ch in source.chars() {
            let ch_width = UnicodeWidthChar::width(ch).unwrap_or(0);
            if col < start_col {
                col += ch_width;
                continue;
            }
            if taken + ch_width > width {
                return;
            }
            visit(ch);
            taken += ch_width;
        }
    }
}

// The shimmer is non-base only inside a six-column band. At most six positive-width
// characters plus the base runs on either side can therefore produce distinct contiguous
// styles; the optional heart needs one more span.
const TITLE_MAX_STYLE_RUNS: usize = 8;

/// Build the animated now-playing title line: the shimmering title with marquee scroll and the
/// pulsing `♥` marker when the track is liked.
pub fn title_line(app: &App, title: &str, artist: &str, liked: bool, width: u16) -> Line<'static> {
    let f = app.anim_frame();
    let mut spans: Vec<Span<'static>> =
        Vec::with_capacity(TITLE_MAX_STYLE_RUNS + usize::from(liked));

    // Leading heart marker (only when the track is favourited), pulsing.
    if liked {
        let t = wave(f, 28);
        let style = Style::default()
            .fg(lerp_color(
                theme::color(R::Error),
                theme::color(R::AccentAlt),
                t,
            ))
            .add_modifier(Modifier::BOLD);
        spans.push(Span::styled("♥ ", style));
    }

    let base = theme::color(R::TextPrimary);
    let bright = theme::color(R::Accent);
    let used = if liked { 2 } else { 0 };
    let avail = (width as usize).saturating_sub(used);
    let total = UnicodeWidthStr::width(title)
        .saturating_add(UnicodeWidthStr::width(TITLE_SEPARATOR))
        .saturating_add(UnicodeWidthStr::width(artist));

    // Long titles scroll; short ones sit still. `•`-separated wrap-around for a clean loop.
    let window = if total > avail && avail > 4 {
        let period = total
            .saturating_add(UnicodeWidthStr::width(TITLE_LOOP_GAP))
            .max(1);
        let start = (f / 4) as usize % period;
        Some((start, avail))
    } else {
        None
    };

    // A bright band sweeps across the characters (shimmer). Outside the ~6-cell band
    // the interpolation factor is exactly 0, so the whole tail shares one Style —
    // group equal-style runs into one Span each instead of one heap String per char
    // (this runs at the animation FPS). Visit the source strings twice instead of allocating
    // an intermediate window: once to size the phase and once to build only the owned runs
    // required by the returned `Line<'static>`.
    let mut visible_chars = 0usize;
    for_each_title_window_char(title, artist, window, |_| visible_chars += 1);
    let span_len = visible_chars as f64 + 8.0;
    let head = (f as f64 / 2.0) % span_len;
    let mut col = 0.0f64;
    let mut builder = RunBuilder::new(spans);
    for_each_title_window_char(title, artist, window, |ch| {
        let d = (col - head).abs();
        let b = (1.0 - d / 3.0).clamp(0.0, 1.0);
        let style = Style::default()
            .fg(lerp_color(base, bright, b))
            .add_modifier(Modifier::BOLD);
        builder.push(ch, style);
        col += UnicodeWidthChar::width(ch).unwrap_or(1) as f64;
    });
    spans = builder.finish();
    Line::from(spans).alignment(Alignment::Center)
}

/// The outer border style, "breathing" between the border colour and the accent.
pub fn border_style(app: &App, base: Style) -> Style {
    let t = wave(app.anim_frame(), 90);
    base.fg(lerp_color(
        theme::color(R::BorderPrimary),
        theme::color(R::Accent),
        t,
    ))
}

/// The transport-controls style, pulsing between the control colour and the alt-accent.
pub fn controls_style(app: &App, base: Style) -> Style {
    let t = wave(app.anim_frame(), 36);
    base.fg(lerp_color(
        theme::color(R::PlayerControl),
        theme::color(R::AccentAlt),
        t,
    ))
}

/// A short spinner glyph for the front of the status line. Frames come from the well-known
/// `throbber-widgets-tui` braille set.
pub fn spinner_prefix(app: &App) -> &'static str {
    let syms = throbber_widgets_tui::BRAILLE_EIGHT.symbols;
    let i = (app.anim_frame() / 2) as usize % syms.len();
    syms[i]
}

/// One-cell bar levels: eighth-blocks.
const BLOCKS: [char; 8] = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];
const EQ_BAR_COUNT: usize = 5;
const EQ_SEPARATOR_MAX_BYTES: usize = 4;
const EQ_BARS_UTF8_CAPACITY: usize = EQ_BAR_COUNT * 3 + EQ_SEPARATOR_MAX_BYTES;

/// A row of faux VU bars (`▁▂▃▅▇`) for the status line.
/// Procedural (no real audio tap) — each bar mixes two out-of-phase waves so it looks lively.
pub fn eq_bars(app: &App) -> String {
    let blocks = &BLOCKS;
    let f = app.anim_frame();
    // Every bar glyph is at most three UTF-8 bytes. Reserving columns (`5`) made
    // the normal five-glyph string grow twice (5 -> 10 -> 20); reserve its byte ceiling plus the
    // widest separator that `control_box` prefixes in place after this returns.
    let mut s = String::with_capacity(EQ_BARS_UTF8_CAPACITY);
    for i in 0..EQ_BAR_COUNT as u64 {
        let t = wave(f + i * 7, 16 + i * 3) * 0.6 + wave(f * 2 + i * 5, 9 + i) * 0.4;
        let idx = (t * (blocks.len() - 1) as f64).round() as usize;
        s.push(blocks[idx.min(blocks.len() - 1)]);
    }
    s
}

/// Overlay a bright "comet" sweeping across the filled portion of the seekbar gauge (just recolours
/// cell backgrounds, so the time label stays put).
pub fn seekbar_overlay(frame: &mut Frame, app: &App, area: Rect, ratio: f64) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    let filled = (f64::from(area.width) * ratio).round() as u16;
    if filled == 0 {
        return;
    }
    let f = app.anim_frame();
    let head = (f % u64::from(filled)) as u16;
    let gauge = theme::color(R::GaugeFilled);
    let buf = frame.buffer_mut();
    // A 3-cell comet, brightest at the head, fading behind it.
    for k in 0..3u16 {
        if head < k {
            continue;
        }
        let x = area.x + head - k;
        if head - k >= filled {
            continue;
        }
        let t = 1.0 - f64::from(k) / 3.0;
        if let Some(cell) = buf.cell_mut((x, area.y)) {
            cell.set_bg(lerp_color(gauge, Color::Rgb(255, 255, 255), t));
        }
    }
}

/// Equal-style run grouper for character-by-character line builders (these run at animation
/// FPS, so they emit one `Span` per style-run instead of one heap `String` per char).
struct RunBuilder {
    spans: Vec<Span<'static>>,
    run: String,
    style: Option<Style>,
}

impl RunBuilder {
    fn new(spans: Vec<Span<'static>>) -> Self {
        Self {
            spans,
            run: String::new(),
            style: None,
        }
    }

    fn push(&mut self, ch: char, style: Style) {
        if self.style != Some(style) {
            self.flush();
            self.style = Some(style);
        }
        self.run.push(ch);
    }

    fn flush(&mut self) {
        if let Some(style) = self.style.take()
            && !self.run.is_empty()
        {
            self.spans
                .push(Span::styled(std::mem::take(&mut self.run), style));
        }
        self.run.clear();
    }

    fn finish(mut self) -> Vec<Span<'static>> {
        self.flush();
        self.spans
    }
}

/// Smooth sub-second seekbar fill: interpolates the gauge between mpv's ~1 Hz `time-pos`
/// reports using the same `time_pos_at` anchor the OS media session interpolates with.
/// Returns `base` untouched when playback is paused or the clock isn't running — so a parked
/// app never creeps.
pub fn smooth_seek_ratio(app: &App, base: f64) -> f64 {
    if app.playback.paused || !app.animation_active() {
        return base;
    }
    let (Some(pos), Some(at), Some(dur)) = (
        app.playback.time_pos,
        app.playback.time_pos_at,
        app.playback.duration,
    ) else {
        return base;
    };
    if dur <= 0.0 {
        return base;
    }
    let live = pos + at.elapsed().as_secs_f64() * app.playback.speed.max(0.0);
    // Defence-in-depth: a non-finite `live` (a stray NaN/inf position slipping past
    // ingestion) would make `(live/dur).clamp(..)` stay NaN and panic ratatui's
    // `Gauge::ratio`. Coalesce to 0 so the seekbar renders empty instead of crashing.
    (crate::util::finite_or(live, 0.0) / dur).clamp(0.0, 1.0)
}

/// A bright ripple expanding from the seekbar head right after a seek, so the jump target is
/// unmissable. Recolours cell backgrounds only (like the comet), so the time label stays put.
pub fn seek_flash_overlay(frame: &mut Frame, app: &App, area: Rect, ratio: f64) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    let Some(t) = fx_t(app, app.fx.seek, fx_window::SEEK_MS) else {
        return;
    };
    let spread = ease_out_cubic(t);
    let head = ((f64::from(area.width) * ratio) as u16).min(area.width.saturating_sub(1));
    let radius = 1.0 + spread * 5.0;
    let gauge = theme::color(R::GaugeFilled);
    let empty = theme::color(R::GaugeEmpty);
    let buf = frame.buffer_mut();
    for dx in -6i32..=6 {
        let d = dx.unsigned_abs() as f64;
        if d > radius {
            continue;
        }
        let x = i32::from(area.x) + i32::from(head) + dx;
        if x < i32::from(area.x) || x >= i32::from(area.right()) {
            continue;
        }
        // Brightest at the head, fading with distance and as the ripple dies out.
        let b = (1.0 - d / radius.max(1.0)) * (1.0 - t);
        if let Some(cell) = buf.cell_mut((x as u16, area.y)) {
            let under = if (x - i32::from(area.x)) as f64 / f64::from(area.width.max(1)) < ratio {
                gauge
            } else {
                empty
            };
            cell.set_bg(lerp_color(under, Color::Rgb(255, 255, 255), b * 0.9));
        }
    }
}

/// A transient volume gauge flashed directly over the transport strip's `vol - 50% +`
/// cluster whenever the volume changes (keys, wheel, or remote) — hold for two thirds of
/// the window, fade out over the last third. `area` is the cluster's own rect (the caller
/// computes it for the `VolumeArea` hit rect anyway) and the gauge spans it exactly, so it
/// reads as the controls momentarily morphing into a level meter. Paint only: the -/+ hit
/// rects registered underneath are untouched, so the buttons keep taking clicks while
/// covered. `█`/`░` cells only.
pub fn volume_flash_overlay(frame: &mut Frame, app: &App, area: Rect) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    let Some(t) = fx_t(app, app.fx.volume, fx_window::VOLUME_MS) else {
        return;
    };
    let volume = app.playback.volume.clamp(0, 100);
    let edge_blink = if matches!(volume, 0 | 100) {
        // One low-amplitude brightness breath replaces any endpoint size change. It only
        // changes colour: the glyphs, overlay bounds, and transport hit geometry stay fixed.
        0.82 + 0.18 * (std::f64::consts::PI * t).sin()
    } else {
        1.0
    };
    let alpha = ((1.0 - t) * 3.0).clamp(0.0, 1.0) * edge_blink;
    let vol = volume as f64 / 100.0;
    let filled = (vol * f64::from(area.width)).round() as u16;
    let bg = theme::color(R::Background);
    let on = lerp_color(bg, theme::color(R::GaugeFilled), alpha);
    let off = lerp_color(bg, theme::color(R::GaugeEmpty), alpha * 0.6);
    let buf = frame.buffer_mut();
    for i in 0..area.width {
        let (ch, color) = if i < filled {
            ('█', on)
        } else {
            ('░', off)
        };
        put_char(buf, area.x + i, area.y, ch, Style::default().fg(color));
    }
}

/// The title line's letter-cascade intro right after a track change: characters sweep in
/// left-to-right with a bright head, landing on the plain bold title. Centered by a leading
/// pad so the text sits at its final position from the first frame. Takes precedence over the
/// shimmer while its window runs; `None` otherwise (the caller falls through).
pub fn title_intro_line(
    app: &App,
    title: &str,
    artist: &str,
    liked: bool,
    width: u16,
) -> Option<Line<'static>> {
    let t = fx_t(app, app.fx.track_intro, fx_window::TRACK_INTRO_MS)?;
    let heart = if liked { "♥ " } else { "" };
    let body = col_window(&format!("{heart}{title} — {artist}"), 0, width as usize);
    let total = UnicodeWidthStr::width(body.as_str());
    let reveal = ease_out_cubic(t) * (total as f64 + 5.0);
    let pad = (width as usize).saturating_sub(total) / 2;
    let base = theme::color(R::TextPrimary);
    let bright = theme::color(R::Accent);
    let mut b = RunBuilder::new(vec![Span::raw(" ".repeat(pad))]);
    let mut col = 0f64;
    for ch in body.chars() {
        if col >= reveal {
            break;
        }
        // Brightest just behind the reveal head, settling to the plain title colour.
        let glow = (1.0 - (reveal - col) / 5.0).clamp(0.0, 1.0);
        let style = Style::default()
            .fg(lerp_color(base, bright, glow))
            .add_modifier(Modifier::BOLD);
        b.push(ch, style);
        col += UnicodeWidthChar::width(ch).unwrap_or(1) as f64;
    }
    Some(Line::from(b.finish()).alignment(Alignment::Left))
}

/// The transient status message typing itself in with a bright caret head — shared by every
/// view's status band. Reads the text and kind straight off [`App::status`]; `None` when the
/// window has passed (callers render their plain centered line).
///
/// Doubles as the error-shake surface: an error message's centering pad oscillates
/// side-to-side with a decaying amplitude for the same window, composed with the typewriter.
pub fn status_toast_line(app: &App, width: u16) -> Option<Line<'static>> {
    let shake_on = matches!(app.status.kind, crate::app::StatusKind::Error);
    let text = app.status.text.as_str();
    if text.is_empty() {
        return None;
    }
    let cols = UnicodeWidthStr::width(text);
    let window_ms = fx_window::toast_ms(cols);
    let t = fx_t(app, app.fx.toast, window_ms)?;
    // The window is type-time plus a fixed glow tail; typing progress maps onto the type
    // portion so the last characters land just before the tail starts.
    let type_frac = 1.0 - 250.0 / window_ms as f64;
    let progress = (t / type_frac.max(0.05)).min(1.0);
    let shown = col_window(text, 0, width as usize);
    let shown_cols = UnicodeWidthStr::width(shown.as_str());
    let reveal = progress * shown_cols as f64;
    let role = match app.status.kind {
        crate::app::StatusKind::Error => R::Error,
        crate::app::StatusKind::Info => R::Success,
    };
    let style = theme::style(role);
    let mut pad = (width as usize).saturating_sub(shown_cols) / 2;
    if shake_on {
        // ~6 swings over the window, ±2 columns, dying out toward the end.
        let swing = (t * std::f64::consts::TAU * 6.0).sin() * 2.0 * (1.0 - t);
        pad = pad.saturating_add_signed(swing.round() as isize);
    }
    let mut b = RunBuilder::new(vec![Span::raw(" ".repeat(pad))]);
    let mut col = 0f64;
    for ch in shown.chars() {
        if col >= reveal {
            break;
        }
        b.push(ch, style);
        col += UnicodeWidthChar::width(ch).unwrap_or(1) as f64;
    }
    let mut spans = b.finish();
    if progress < 1.0 && (col as usize) < width as usize {
        // The typing head: a block caret in the accent colour.
        spans.push(Span::styled("\u{2588}", theme::style(R::Accent)));
    }
    Some(Line::from(spans).alignment(Alignment::Left))
}

/// A little burst of hearts and sparks radiating from the title when the current track is
/// liked. Drawn over the title row and the blank gap rows directly above/below it; the row of
/// cells the title text itself occupies (`occupied_cols`, centered) is left untouched so the
/// words never glitch.
pub(in crate::ui) fn like_burst_active(app: &App, width: u16) -> bool {
    width >= 12 && fx_t(app, app.fx.like, fx_window::LIKE_MS).is_some()
}

pub fn like_burst_overlay(frame: &mut Frame, app: &App, area: Rect, occupied_cols: u16) {
    if !like_burst_active(app, area.width) {
        return;
    }
    let Some(t) = fx_t(app, app.fx.like, fx_window::LIKE_MS) else {
        return;
    };
    let spread = ease_out_cubic(t);
    const GLYPHS: [char; 5] = ['♥', '✦', '·', '*', '♥'];
    let color = lerp_color(theme::color(R::Error), theme::color(R::AccentAlt), t);
    let cx = i32::from(area.x) + i32::from(area.width) / 2;
    let cy = i32::from(area.y);
    let keep_lo = cx - i32::from(occupied_cols) / 2 - 1;
    let keep_hi = cx + i32::from(occupied_cols) / 2 + 1;
    let buf = frame.buffer_mut();
    for i in 0..12u64 {
        // Sparks die off one by one toward the end instead of all vanishing at once.
        if t > 0.55 && hash32(i * 97).is_multiple_of(3) {
            continue;
        }
        let ang = (i as f64 / 12.0 + f64::from(hash32(i) % 100) / 900.0) * std::f64::consts::TAU;
        let x = cx + (ang.cos() * (2.0 + spread * 14.0)).round() as i32;
        let y = cy + (ang.sin() * (0.4 + spread * 1.7)).round() as i32;
        if y < cy - 1 || y > cy + 1 {
            continue;
        }
        if x < i32::from(area.x) || x >= i32::from(area.right()) {
            continue;
        }
        if y == cy && x >= keep_lo && x <= keep_hi {
            continue; // never overwrite the title text itself
        }
        let g = GLYPHS[(hash32(i * 31) as usize) % GLYPHS.len()];
        put_char(buf, x as u16, y as u16, g, Style::default().fg(color));
    }
}

/// The focused list-selection bar, breathing gently toward the accent colour. Identity when
/// the style has no background to breathe.
pub fn selection_style(app: &App, base: Style) -> Style {
    let Some(bg) = base.bg else { return base };
    let t = wave(app.anim_frame(), app.anim_ms_frames(2800)) * 0.35;
    base.bg(lerp_color(bg, theme::color(R::Accent), t))
}

/// A blinking block caret for text inputs, breathing between its own colour and `bg` (~1.1 s
/// cycle, ~60% on so it reads as a caret, not a strobe). `base` is the style the call site
/// renders its solid block with.
pub fn caret_span(app: &App, base: Style, bg: Color) -> Span<'static> {
    let on = base.fg.unwrap_or_else(|| theme::color(R::Accent));
    let alpha = (wave(app.anim_frame(), app.anim_ms_frames(1100)) * 1.6).clamp(0.0, 1.0);
    Span::styled("\u{2588}", base.fg(lerp_color(bg, on, alpha)))
}

/// Blink for string-composed carets (the settings text editor's `▏`): the caret char while
/// on, a plain space while off. Same cadence as [`caret_span`]; always one cell.
pub fn caret_char(app: &App) -> char {
    let period = app.anim_ms_frames(1100);
    if app.anim_frame() % period < period * 3 / 5 {
        '▏'
    } else {
        ' '
    }
}

/// Which tab strip a pop applies to: the top nav bar (armed by a screen switch) or an
/// in-view tab bar (Library / Settings tabs).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TabPop {
    Nav,
    Inner,
}

/// The active tab's style right after a switch: a bright accent wash that settles onto the
/// normal selection colours. Identity when no pop is running.
pub fn active_tab_style(app: &App, pop: TabPop, base: Style) -> Style {
    let start = match pop {
        TabPop::Nav => app.fx.switch.map(|(f, _)| f),
        TabPop::Inner => app.fx.tabbar,
    };
    let Some(t) = fx_t(app, start, fx_window::SWITCH_MS) else {
        return base;
    };
    let glow = 1.0 - ease_out_cubic(t);
    let mut out = base;
    if let Some(bg) = base.bg {
        out = out.bg(lerp_color(bg, theme::color(R::Accent), glow * 0.8));
    }
    out
}

/// Popup fade-in: while the window runs, every cell of a just-opened popup is blended up from
/// the popup background, so the box materializes instead of appearing at once. Runs as a
/// post-pass from `seal_popup_background` (after Reset backgrounds are sealed, so every cell
/// has a concrete colour to blend from). A no-op the moment the window ends.
pub fn popup_fade_overlay(frame: &mut Frame, app: &App, area: Rect) {
    let Some(t) = fx_t(app, app.fx.popup, fx_window::POPUP_MS) else {
        return;
    };
    let alpha = ease_out_cubic(t);
    let from = crate::ui::popup_bg();
    let buf = frame.buffer_mut();
    for y in area.top()..area.bottom() {
        for x in area.left()..area.right() {
            if let Some(cell) = buf.cell_mut((x, y)) {
                let fg = lerp_color(from, cell.fg, alpha);
                let bg = lerp_color(from, cell.bg, alpha);
                cell.set_fg(fg).set_bg(bg);
            }
        }
    }
}

/// Animated trailing dots for an in-progress label (`Searching`, `…thinking`): cycles
/// `∅ → . → .. → ...` about three times a second, padded to a fixed three cells so the line
/// never shifts.
pub fn activity_dots(app: &App) -> &'static str {
    let step = (app.anim_frame() / app.anim_ms_frames(350).max(1)) % 4;
    const DOTS: [&str; 4] = ["   ", ".  ", ".. ", "..."];
    DOTS[step as usize]
}

/// A spinner glyph standing in for the `⬇` of a *running* download's status tag, so live
/// progress reads as activity at a glance.
pub fn download_spinner(app: &App) -> &'static str {
    let syms = throbber_widgets_tui::BRAILLE_EIGHT.symbols;
    let i = (app.anim_frame() / 2) as usize % syms.len();
    syms[i]
}

/// The current synced-lyric line's style: breathes toward the accent, with a bright flash as
/// a line first becomes current (armed by the central lyric-index diff).
pub fn lyrics_current_style(app: &App, base: Style) -> Style {
    let breathe = wave(app.anim_frame(), app.anim_ms_frames(2400)) * 0.35;
    let mut fg = lerp_color(
        theme::color(R::LyricsCurrent),
        theme::color(R::Accent),
        breathe,
    );
    if let Some(t) = fx_t(app, app.fx.lyric, fx_window::LYRIC_MS) {
        fg = lerp_color(theme::color(R::AccentAlt), fg, ease_out_cubic(t));
    }
    base.fg(fg)
}

/// A two-cell mini VU marker for the queue window's now-playing row — the moving-bars version
/// of the static `▸ `. Same visual language as the status-line VU; `None` when paused, so the
/// marker freezes back to `▸ `.
pub fn queue_marker(app: &App) -> Option<String> {
    if app.playback.paused {
        return None;
    }
    let blocks = &BLOCKS;
    let f = app.anim_frame();
    let mut s = String::with_capacity(8);
    for i in 0..2u64 {
        let t = wave(f + i * 5, 14 + i * 4) * 0.7 + wave(f * 2 + i * 3, 9) * 0.3;
        let idx = (t * (blocks.len() - 1) as f64).round() as usize;
        s.push(blocks[idx.min(blocks.len() - 1)]);
    }
    Some(s)
}

const ABOUT_SPARKLE_GLYPHS: [char; 6] = ['✦', '✧', '·', '*', '✦', '·'];

/// Twinkling sparkles on the blank cells around the About card's icon. Positions are hashed
/// (stable) per zone size; each star breathes on its own phase between the subtle and the
/// alt-accent colour. Never writes over a non-blank cell — and never inside `keep_clear`
/// (the icon's rect), whose cells look blank when a native graphics protocol draws the icon.
pub fn about_sparkles(frame: &mut Frame, app: &App, zone: Rect, keep_clear: Rect) {
    if zone.width < 10 || zone.height < 2 {
        return;
    }
    let f = app.anim_frame();
    let dim = theme::color(R::TextSubtle);
    let bright = theme::color(R::AccentAlt);
    let count = (u32::from(zone.width) / 4).clamp(6, 16);
    let buf = frame.buffer_mut();
    for i in 0..u64::from(count) {
        let x = zone.left() + (hash32(i * 3 + 1) % u32::from(zone.width)) as u16;
        let y = zone.top() + (hash32(i * 7 + 2) % u32::from(zone.height)) as u16;
        if keep_clear.contains(ratatui::layout::Position { x, y }) {
            continue;
        }
        let phase = u64::from(hash32(i * 11 + 3) % 60);
        let tw = wave(f + phase, app.anim_ms_frames(1600));
        if tw < 0.25 {
            continue; // fully dark part of the twinkle — leave the cell alone
        }
        if let Some(cell) = buf.cell_mut((x, y)) {
            if cell.symbol() != " " {
                continue;
            }
            let g = ABOUT_SPARKLE_GLYPHS[(hash32(i * 13) as usize) % ABOUT_SPARKLE_GLYPHS.len()];
            cell.set_char(g).set_fg(lerp_color(dim, bright, tw));
        }
    }
}

/// The About card's `Rossignol  vX.Y.Z` name line with a gradient band sweeping across the
/// brand.
pub fn about_brand_line(app: &App, name: &str, version: &str) -> Line<'static> {
    let f = app.anim_frame();
    let base = theme::color(R::TextPrimary);
    let bright = theme::color(R::TextSubtle);
    let bg = crate::ui::popup_bg();
    let span_len = name.chars().count() as f64 + 6.0;
    let head = (f as f64 / 3.0) % span_len;
    let mut b = RunBuilder::new(Vec::new());
    for (i, ch) in name.chars().enumerate() {
        let d = (i as f64 - head).abs();
        let glow = (1.0 - d / 3.0).clamp(0.0, 1.0);
        b.push(
            ch,
            Style::default()
                .fg(lerp_color(base, bright, glow))
                .bg(bg)
                .add_modifier(Modifier::BOLD),
        );
    }
    let mut spans = b.finish();
    spans.push(Span::styled(
        format!("  v{version}"),
        theme::style(R::TextMuted).bg(bg),
    ));
    Line::from(spans)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{App, Msg, ScrollSurface};
    use std::time::{Duration, Instant};

    fn advance_frames(app: &mut App, frames: u64) {
        for _ in 0..frames {
            app.update(Msg::AnimTick);
        }
    }

    fn line_text(line: &Line<'_>) -> String {
        line.spans
            .iter()
            .map(|span| span.content.as_ref())
            .collect::<Vec<_>>()
            .join("")
    }

    fn line_cells(line: &Line<'_>) -> Vec<(char, Style)> {
        line.spans
            .iter()
            .flat_map(|span| {
                span.content
                    .chars()
                    .map(move |ch| (ch, line.style.patch(span.style)))
            })
            .collect()
    }

    /// Cell/style oracle for the allocation-heavy title implementation that first composed an
    /// owned body/window and then walked its characters. Keeping this test-only reference makes
    /// the optimized visitor prove the exact rendered contract without restoring its hot-path
    /// allocations.
    fn previous_title_cells(
        app: &App,
        title: &str,
        artist: &str,
        liked: bool,
        width: u16,
    ) -> Vec<(char, Style)> {
        let f = app.anim_frame();
        let mut cells = Vec::new();
        if liked {
            let t = wave(f, 28);
            let style = Style::default()
                .fg(lerp_color(
                    theme::color(R::Error),
                    theme::color(R::AccentAlt),
                    t,
                ))
                .add_modifier(Modifier::BOLD);
            cells.extend([('♥', style), (' ', style)]);
        }

        let body = format!("{title}{TITLE_SEPARATOR}{artist}");

        let used = if liked { 2 } else { 0 };
        let avail = usize::from(width).saturating_sub(used);
        let window = if UnicodeWidthStr::width(body.as_str()) > avail && avail > 4 {
            let loop_s = format!("{body}{TITLE_LOOP_GAP}");
            let period = UnicodeWidthStr::width(loop_s.as_str()).max(1);
            let start = (f / 4) as usize % period;
            col_window(&format!("{loop_s}{loop_s}"), start, avail)
        } else {
            body
        };
        let base = theme::color(R::TextPrimary);
        let bright = theme::color(R::Accent);
        let span_len = window.chars().count() as f64 + 8.0;
        let head = (f as f64 / 2.0) % span_len;
        let mut col = 0.0f64;
        for ch in window.chars() {
            let d = (col - head).abs();
            let glow = (1.0 - d / 3.0).clamp(0.0, 1.0);
            let style = Style::default()
                .fg(lerp_color(base, bright, glow))
                .add_modifier(Modifier::BOLD);
            cells.push((ch, style));
            col += UnicodeWidthChar::width(ch).unwrap_or(1) as f64;
        }
        cells
    }

    /// Event-driven helpers are inert until their window is armed, and the style helpers are
    /// identity outside their windows or without a background to work on.
    #[test]
    fn idle_helpers_are_a_no_op() {
        let mut app = App::new(100);
        app.status.text = "Saved: something".to_owned();
        let base = Style::default().fg(Color::Rgb(9, 8, 7));

        assert!(title_intro_line(&app, "Title", "Artist", false, 40).is_none());
        assert!(status_toast_line(&app, 40).is_none());
        assert!(
            queue_marker(&app).is_some(),
            "paused flag is false on a fresh app"
        );
        assert_eq!(
            selection_style(&app, base),
            base,
            "no background to breathe"
        );
        assert_eq!(active_tab_style(&app, TabPop::Nav, base), base);
        assert_eq!(smooth_seek_ratio(&app, 0.42), 0.42);
    }

    /// One-shots are inert until armed: the render helpers stay `None` while no fx window has
    /// been triggered; arming a slot produces output for the window's duration.
    #[test]
    fn one_shots_require_an_armed_window() {
        let mut app = App::new(100);
        app.status.text = "hello".to_owned();
        // Nothing armed → nothing to draw.
        assert!(title_intro_line(&app, "T", "A", false, 40).is_none());
        assert!(status_toast_line(&app, 40).is_none());
        // Armed → the helpers produce output while the window runs.
        app.fx.track_intro = Some(0);
        app.fx.toast = Some(0);
        assert!(title_intro_line(&app, "T", "A", false, 40).is_some());
        assert!(status_toast_line(&app, 40).is_some());
    }

    #[test]
    fn enabled_element_helpers_return_visible_values() {
        let mut app = App::new(100);
        advance_frames(&mut app, 18);

        let line = title_line(&app, "A Very Long Animated Title", "Artist", true, 14);
        let text = line_text(&line);
        assert!(text.contains('♥') || text.contains("Title") || text.contains("Artist"));

        assert!(!spinner_prefix(&app).is_empty());
        assert_eq!(eq_bars(&app).chars().count(), 5);

        let base = Style::default().fg(Color::Rgb(1, 2, 3));
        assert_ne!(border_style(&app, base).fg, base.fg);
        assert_ne!(controls_style(&app, base).fg, base.fg);
    }

    #[test]
    fn title_window_visitor_matches_the_previous_composed_string_bytes() {
        for (title, artist) in [
            ("A Very Long Animated Title", "Artist"),
            ("긴 애니메이션 제목", "가수"),
            ("Cafe\u{301} Mix", "DJ Wide 界"),
        ] {
            let body = format!("{title}{TITLE_SEPARATOR}{artist}");
            let loop_s = format!("{body}{TITLE_LOOP_GAP}");
            let period = UnicodeWidthStr::width(loop_s.as_str()).max(1);
            for avail in [5usize, 9, 14, 23] {
                if UnicodeWidthStr::width(body.as_str()) <= avail {
                    continue;
                }
                // `start = 1` deliberately lands inside the first double-width Korean glyph;
                // `start = 4` reaches the combining-mark case. These preserve the old
                // column-window edge semantics, not just ordinary ASCII boundaries.
                for start in [0usize, 1, 2, 3, 4, 5, period / 2, period - 1] {
                    let expected = col_window(&format!("{loop_s}{loop_s}"), start, avail);
                    let mut actual = String::new();
                    for_each_title_window_char(title, artist, Some((start, avail)), |ch| {
                        actual.push(ch);
                    });
                    assert_eq!(
                        actual, expected,
                        "title={title:?} artist={artist:?} start={start} avail={avail}"
                    );
                }
            }
        }
    }

    #[test]
    fn title_line_matches_previous_cells_and_styles_across_frames() {
        let mut app = App::new(100);
        let mut advanced = 0;
        for target in [0u64, 1, 4, 17, 76, 240] {
            advance_frames(&mut app, target - advanced);
            advanced = target;
            for (title, artist) in [
                ("A Very Long Animated Title", "Artist"),
                ("긴 애니메이션 제목", "가수"),
                ("Cafe\u{301} Mix", "DJ Wide 界"),
                ("", ""),
            ] {
                for liked in [false, true] {
                    for width in [3u16, 5, 14, 40, 100] {
                        let line = title_line(&app, title, artist, liked, width);
                        assert_eq!(line.alignment, Some(Alignment::Center));
                        assert_eq!(
                            line_cells(&line),
                            previous_title_cells(&app, title, artist, liked, width),
                            "title={title:?} artist={artist:?} frame={} width={width} liked={liked}",
                            app.anim_frame()
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn title_line_keeps_static_owned_output() {
        let app = App::new(100);
        let line: Line<'static> = {
            let title = String::from("ephemeral title");
            let artist = String::from("ephemeral artist");
            title_line(&app, &title, &artist, false, 40)
        };
        assert_eq!(line_text(&line), "ephemeral title — ephemeral artist");
    }

    #[test]
    fn eq_bars_match_the_previous_formula_without_utf8_growth() {
        let mut app = App::new(100);
        for _ in 0..80 {
            let blocks = &BLOCKS;
            let f = app.anim_frame();
            let expected: String = (0..EQ_BAR_COUNT as u64)
                .map(|i| {
                    let t = wave(f + i * 7, 16 + i * 3) * 0.6 + wave(f * 2 + i * 5, 9 + i) * 0.4;
                    let idx = (t * (blocks.len() - 1) as f64).round() as usize;
                    blocks[idx.min(blocks.len() - 1)]
                })
                .collect();
            let actual = eq_bars(&app);
            assert_eq!(actual, expected);
            assert!(actual.capacity() >= actual.len() + EQ_SEPARATOR_MAX_BYTES);
            advance_frames(&mut app, 1);
        }
    }

    #[test]
    fn selected_marquee_tracks_overflow_and_cursor_identity() {
        let mut app = App::new(100);
        let text = "A title that is much too wide for the visible row";

        assert_eq!(
            selected_marquee(&app, ScrollSurface::Library, 0, "short", 20),
            "short"
        );

        let first = selected_marquee(&app, ScrollSurface::Library, 0, text, 12);
        assert!(app.bridges.marquee_ran.get());
        assert_eq!(
            app.bridges.marquee_key.get(),
            Some((ScrollSurface::Library, 0))
        );

        advance_frames(&mut app, 60);
        let later = selected_marquee(&app, ScrollSurface::Library, 0, text, 12);
        assert_ne!(first, later);

        let reset = selected_marquee(&app, ScrollSurface::Search, 2, text, 12);
        assert_eq!(
            app.bridges.marquee_key.get(),
            Some((ScrollSurface::Search, 2))
        );
        assert!(reset.starts_with("A title"));
    }

    #[test]
    fn one_shot_and_ui_helpers_produce_expected_output_when_armed() {
        let mut app = App::new(100);
        app.fx.track_intro = Some(0);
        app.fx.toast = Some(0);
        app.fx.switch = Some((0, crate::app::Mode::Search));
        app.fx.tabbar = Some(0);
        app.fx.lyric = Some(0);
        app.status.text = "Saved track".to_owned();
        advance_frames(&mut app, 3);

        assert!(
            line_text(&title_intro_line(&app, "Title", "Artist", true, 40).unwrap()).contains('♥')
        );
        assert!(line_text(&status_toast_line(&app, 40).unwrap()).contains("Sav"));
        assert_eq!(activity_dots(&app).len(), 3);
        assert!(!download_spinner(&app).is_empty());
        assert!(queue_marker(&app).is_some_and(|s| s.chars().count() == 2));
        assert!(line_text(&about_brand_line(&app, "rossignol", "1.2.3")).contains("1.2.3"));

        let base = Style::default()
            .fg(Color::Rgb(200, 200, 200))
            .bg(Color::Rgb(10, 10, 10));
        assert_ne!(active_tab_style(&app, TabPop::Nav, base).bg, base.bg);
        assert_ne!(active_tab_style(&app, TabPop::Inner, base).bg, base.bg);
        assert_ne!(lyrics_current_style(&app, base).fg, base.fg);
        advance_frames(&mut app, 40); // let the breathing bar leave its resting colour
        assert_ne!(selection_style(&app, base).bg, base.bg);
        assert_eq!(
            caret_span(&app, base, Color::Rgb(0, 0, 0)).content,
            "\u{2588}"
        );

        let period = app.anim_ms_frames(1100);
        let current = app.anim_frame();
        advance_frames(&mut app, period.saturating_sub(current));
        assert_eq!(caret_char(&app), '▏');
        let target = period + period * 4 / 5;
        let current = app.anim_frame();
        advance_frames(&mut app, target.saturating_sub(current));
        assert_eq!(caret_char(&app), ' ');
    }

    #[test]
    fn smooth_seek_ratio_guards_paused_missing_and_nonfinite_state() {
        let mut app = App::new(100);
        assert_eq!(smooth_seek_ratio(&app, 0.25), 0.25);

        app.playback.paused = true;
        app.playback.time_pos = Some(10.0);
        app.playback.time_pos_at = Some(Instant::now() - Duration::from_secs(2));
        app.playback.duration = Some(100.0);
        assert_eq!(smooth_seek_ratio(&app, 0.25), 0.25);

        app.playback.paused = false;
        app.playback.time_pos = Some(f64::NAN);
        assert_eq!(smooth_seek_ratio(&app, 0.25), 0.25);
    }
}
