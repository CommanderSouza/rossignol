
use std::sync::Mutex;

use super::*;

/// Shared byte sink: `CrosstermBackend::writer()` is unstable-gated, so tests keep
/// their own handle to the buffer the backend writes into.
#[derive(Clone, Default)]
struct CaptureWriter(Arc<Mutex<Vec<u8>>>);

impl Write for CaptureWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn backend_with_percent(percent: u16) -> (ZoomBackend<CaptureWriter>, CaptureWriter) {
    let zoom = ZoomHandle::default();
    zoom.set_mode(ZoomMode::Osc66);
    zoom.set(percent);
    let sink = CaptureWriter::default();
    let backend = ZoomBackend::new(CrosstermBackend::new(sink.clone()), zoom);
    (backend, sink)
}

fn drawn_bytes(sink: &CaptureWriter) -> String {
    String::from_utf8(sink.0.lock().unwrap().clone()).unwrap()
}

fn clear_drawn_bytes(sink: &CaptureWriter) {
    sink.0.lock().unwrap().clear();
}

fn cell(sym: &str) -> Cell {
    let mut c = Cell::default();
    c.set_symbol(sym);
    c
}

#[test]
fn handle_snaps_to_supported_levels() {
    let zoom = ZoomHandle::default();
    assert_eq!(zoom.percent(), 100);
    assert_eq!(zoom.scale(), 1);
    assert!(!zoom.supported(), "mode defaults to None");
    assert_eq!(zoom.set(300), 100, "without a mode nothing zooms");
    zoom.set_mode(ZoomMode::Osc66);
    assert_eq!(zoom.set(500), 300);
    assert_eq!(zoom.scale(), 3);
    assert_eq!(zoom.set(160), 150, "snaps to the nearest level");
    assert_eq!(
        zoom.scale(),
        2,
        "fractional levels still coarsen the grid by 2"
    );
    assert_eq!(zoom.set(0), 100);
}

#[test]
fn expired_zoom_probe_budget_writes_nothing() {
    let mut output = Vec::new();

    assert!(!probe_osc66_with_output(&mut output, Some(Instant::now())));
    assert!(output.is_empty());
}

#[test]
fn steps_walk_the_level_ladder_and_saturate() {
    let up: Vec<u16> = LEVELS.iter().map(|&l| step(l, true)).collect();
    assert_eq!(up, vec![125, 150, 175, 200, 250, 300, 300]);
    let down: Vec<u16> = LEVELS.iter().map(|&l| step(l, false)).collect();
    assert_eq!(down, vec![100, 100, 125, 150, 175, 200, 250]);
}

#[test]
fn fractional_levels_emit_the_glyph_fraction() {
    let (mut backend, sink) = backend_with_percent(150);
    let a = cell("a");
    backend.draw([(0u16, 0u16, &a)].into_iter()).unwrap();
    backend.flush().unwrap();
    let out = drawn_bytes(&sink);
    assert!(
        out.contains("\x1b]66;s=2:n=3:d=4;a\x1b\\"),
        "150% = 3/4 glyphs on a 2x grid: {out:?}"
    );

    let (mut backend, sink) = backend_with_percent(250);
    let a = cell("a");
    backend.draw([(0u16, 0u16, &a)].into_iter()).unwrap();
    backend.flush().unwrap();
    let out = drawn_bytes(&sink);
    assert!(
        out.contains("\x1b]66;s=3:n=5:d=6;a\x1b\\"),
        "250% = 5/6 glyphs on a 3x grid: {out:?}"
    );
}

#[test]
fn scale_one_emits_no_osc_66() {
    let (mut backend, sink) = backend_with_percent(100);
    let a = cell("a");
    backend.draw([(0u16, 0u16, &a)].into_iter()).unwrap();
    backend.flush().unwrap();
    let out = drawn_bytes(&sink);
    assert!(
        !out.contains("\x1b]66"),
        "scale 1 must stay pass-through: {out:?}"
    );
    assert!(out.contains('a'));
}

#[test]
fn scaled_draw_wraps_runs_and_scales_positions() {
    let (mut backend, sink) = backend_with_percent(200);
    let (a, b) = (cell("a"), cell("b"));
    // Contiguous same-style cells at virtual (3,2)-(4,2) → one OSC run at physical (6,4).
    backend
        .draw([(3u16, 2u16, &a), (4u16, 2u16, &b)].into_iter())
        .unwrap();
    backend.flush().unwrap();
    let out = drawn_bytes(&sink);
    assert!(out.contains("\x1b[5;7H"), "MoveTo must be scaled: {out:?}");
    assert!(
        out.contains("\x1b]66;s=2;ab\x1b\\"),
        "cells must merge into one run: {out:?}"
    );
}

#[test]
fn style_change_splits_runs() {
    let (mut backend, sink) = backend_with_percent(200);
    let a = cell("a");
    let mut b = cell("b");
    b.fg = Color::Red;
    backend
        .draw([(0u16, 0u16, &a), (1u16, 0u16, &b)].into_iter())
        .unwrap();
    backend.flush().unwrap();
    let out = drawn_bytes(&sink);
    assert!(out.contains("\x1b]66;s=2;a\x1b\\"));
    assert!(out.contains("\x1b]66;s=2;b\x1b\\"));
}

#[test]
fn wide_glyphs_keep_runs_contiguous() {
    let (mut backend, sink) = backend_with_percent(200);
    let (han, a) = (cell("한"), cell("a"));
    // "한" occupies virtual 0-1; "a" at virtual 2 continues the run physically.
    backend
        .draw([(0u16, 0u16, &han), (2u16, 0u16, &a)].into_iter())
        .unwrap();
    backend.flush().unwrap();
    let out = drawn_bytes(&sink);
    assert!(
        out.contains("\x1b]66;s=2;한a\x1b\\"),
        "wide glyph must not split the run: {out:?}"
    );
}

#[test]
fn escape_bearing_cells_pass_through_unwrapped() {
    let (mut backend, sink) = backend_with_percent(200);
    let anchor = cell("\x1b_Gi=1\x1b\\");
    backend.draw([(1u16, 1u16, &anchor)].into_iter()).unwrap();
    backend.flush().unwrap();
    let out = drawn_bytes(&sink);
    assert!(out.contains("\x1b_Gi=1\x1b\\"));
    assert!(
        !out.contains("\x1b]66;s=2;\x1b_G"),
        "image anchors must not be OSC-wrapped: {out:?}"
    );
}

fn dhl_backend() -> (ZoomBackend<CaptureWriter>, CaptureWriter, ZoomHandle) {
    let zoom = ZoomHandle::default();
    zoom.set_mode(ZoomMode::Decdhl);
    zoom.set(200);
    let sink = CaptureWriter::default();
    let backend = ZoomBackend::new(CrosstermBackend::new(sink.clone()), zoom.clone());
    (backend, sink, zoom)
}

#[test]
fn decdhl_mode_offers_only_normal_and_double() {
    let zoom = ZoomHandle::default();
    zoom.set_mode(ZoomMode::Decdhl);
    assert_eq!(
        zoom.set(150),
        200,
        "a kitty-saved 150% must stay big, not collapse"
    );
    assert_eq!(zoom.set(125), 100, "barely-zoomed snaps down");
    zoom.set(100);
    assert_eq!(zoom.step(true), 200);
    zoom.set(200);
    assert_eq!(zoom.step(true), 200, "saturates at the top");
    assert_eq!(zoom.step(false), 100);
    assert_eq!(zoom.max_percent(), 200);
    assert_eq!(zoom.scale(), 2);
}

#[test]
fn decdhl_draw_emits_identical_top_and_bottom_halves() {
    let (mut backend, sink, _) = dhl_backend();
    let (a, b) = (cell("a"), cell("b"));
    // Contiguous cells at virtual (3,2)-(4,2): logical column 3, physical rows 4+5.
    backend
        .draw([(3u16, 2u16, &a), (4u16, 2u16, &b)].into_iter())
        .unwrap();
    backend.flush().unwrap();
    let out = drawn_bytes(&sink);
    assert!(
        out.contains("\x1b[5;1H\x1b#3\x1b[5;4Hab"),
        "top half: rendition then logical column: {out:?}"
    );
    assert!(
        out.contains("\x1b[6;1H\x1b#4\x1b[6;4Hab"),
        "bottom half repeats the same text: {out:?}"
    );
    assert!(
        !out.contains("\x1b]66"),
        "no OSC 66 in DECDHL mode: {out:?}"
    );
}

#[test]
fn decdhl_cursor_maps_logical_columns_and_doubled_rows() {
    let (mut backend, sink, _) = dhl_backend();
    backend
        .set_cursor_position(Position { x: 5, y: 3 })
        .unwrap();
    backend.flush().unwrap();
    let out = drawn_bytes(&sink);
    assert!(
        out.contains("\x1b[7;6H"),
        "row doubles, column stays logical: {out:?}"
    );
}

#[test]
fn mouse_scale_is_per_axis_and_matches_the_cursor_geometry() {
    let zoom = ZoomHandle::default();
    // No zoom: identity on both axes.
    assert_eq!(zoom.mouse_scale(), (1, 1));
    // OSC 66 is symmetric — both axes divide by the cell scale.
    zoom.set_mode(ZoomMode::Osc66);
    zoom.set(200);
    assert_eq!(zoom.mouse_scale(), (2, 2));
    // DECDHL doubles the row only; the column stays logical (mirrors
    // `get_cursor_position`, which scales the row and leaves the column alone).
    zoom.set_mode(ZoomMode::Decdhl);
    zoom.set(200);
    assert_eq!(zoom.mouse_scale(), (1, 2));
    // At 100% DECDHL is inert.
    zoom.set(100);
    assert_eq!(zoom.mouse_scale(), (1, 1));
}

#[test]
fn decdhl_raw_image_anchor_is_emitted_once_on_a_primed_pair() {
    let (mut backend, sink, _) = dhl_backend();
    let raw = "\x1bPqSIXEL\x1b\\";
    let anchor = cell(raw);

    backend.draw([(3u16, 2u16, &anchor)].into_iter()).unwrap();
    backend.flush().unwrap();
    let out = drawn_bytes(&sink);

    assert_eq!(out.matches(raw).count(), 1, "raw protocol bytes: {out:?}");
    assert!(out.contains("\x1b[5;1H\x1b#3"), "top row primed: {out:?}");
    assert!(
        out.contains("\x1b[6;1H\x1b#4"),
        "bottom row primed: {out:?}"
    );
    assert!(
        out.contains(&format!("\x1b[5;4H{raw}")),
        "anchor lands at logical x / physical y: {out:?}"
    );
}

#[test]
fn decdhl_primes_all_rows_again_after_physical_height_changes() {
    let (mut backend, sink, _) = dhl_backend();
    backend.physical_rows.set(4);
    backend.draw(std::iter::empty()).unwrap();
    backend.flush().unwrap();
    let first = drawn_bytes(&sink);
    assert_eq!(first.matches("\x1b#3").count(), 2);
    assert_eq!(first.matches("\x1b#4").count(), 2);

    clear_drawn_bytes(&sink);
    backend.physical_rows.set(6);
    backend.draw(std::iter::empty()).unwrap();
    backend.flush().unwrap();
    let resized = drawn_bytes(&sink);
    assert_eq!(resized.matches("\x1b#3").count(), 3);
    assert_eq!(resized.matches("\x1b#4").count(), 3);
}

#[test]
fn leaving_decdhl_resets_each_row_then_clears_exactly_once() {
    let (mut backend, sink, zoom) = dhl_backend();
    backend.physical_rows.set(6);
    let a = cell("a");
    backend.draw([(0u16, 0u16, &a)].into_iter()).unwrap();
    backend.flush().unwrap();

    clear_drawn_bytes(&sink);
    zoom.set(100);
    let n = cell("n");
    backend.draw([(0u16, 0u16, &n)].into_iter()).unwrap();
    backend.flush().unwrap();
    let reset = drawn_bytes(&sink);
    assert_eq!(
        reset.matches("\x1b#5").count(),
        6,
        "reset every row: {reset:?}"
    );
    assert!(reset.contains("\x1b[2J\x1b[H"), "clear and home: {reset:?}");

    clear_drawn_bytes(&sink);
    backend.draw([(1u16, 0u16, &n)].into_iter()).unwrap();
    backend.flush().unwrap();
    let steady = drawn_bytes(&sink);
    assert!(!steady.contains("\x1b#5"), "reset is one-shot: {steady:?}");
    assert!(
        !steady.contains("\x1b[2J\x1b[H"),
        "clear is one-shot: {steady:?}"
    );
}

#[test]
fn virtual_size_divides_by_scale() {
    // size() needs a real tty on the inner backend, so exercise the arithmetic via
    // the cursor mapping instead: virtual (5,3) at scale 3 → physical (15,9).
    let (mut backend, sink) = backend_with_percent(300);
    backend
        .set_cursor_position(Position { x: 5, y: 3 })
        .unwrap();
    backend.flush().unwrap();
    let out = drawn_bytes(&sink);
    assert!(
        out.contains("\x1b[10;16H"),
        "cursor must map to the scaled grid: {out:?}"
    );
}
