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

fn cell(sym: &str) -> Cell {
    let mut c = Cell::default();
    c.set_symbol(sym);
    c
}

#[test]
fn steps_walk_the_level_ladder_and_saturate() {
    let up: Vec<u16> = LEVELS.iter().map(|&l| step(l, true)).collect();
    assert_eq!(up, vec![125, 150, 175, 200, 250, 300, 300]);
    let down: Vec<u16> = LEVELS.iter().map(|&l| step(l, false)).collect();
    assert_eq!(down, vec![100, 100, 125, 150, 175, 200, 250]);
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

fn dhl_backend() -> (ZoomBackend<CaptureWriter>, CaptureWriter, ZoomHandle) {
    let zoom = ZoomHandle::default();
    zoom.set_mode(ZoomMode::Decdhl);
    zoom.set(200);
    let sink = CaptureWriter::default();
    let backend = ZoomBackend::new(CrosstermBackend::new(sink.clone()), zoom.clone());
    (backend, sink, zoom)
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
