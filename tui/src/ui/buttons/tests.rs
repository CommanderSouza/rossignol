
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::layout::{Alignment, Rect};
use ratatui::style::Style;

use super::{INLINE_SEGMENT_WIDTHS, Seg, SegmentWidths, render_segments};
use crate::app::{App, MouseTarget};
use crate::keymap::Action;

#[test]
fn segment_width_scratch_uses_heap_only_beyond_inline_budget() {
    let inline = (0..INLINE_SEGMENT_WIDTHS)
        .map(|_| Seg::label("한"))
        .collect::<Vec<_>>();
    let (widths, total) = SegmentWidths::measure(&inline);
    assert!(!widths.is_heap());
    assert_eq!(widths.as_slice(), vec![2; INLINE_SEGMENT_WIDTHS]);
    assert_eq!(total, (INLINE_SEGMENT_WIDTHS as u16) * 2);

    let heap = (0..=INLINE_SEGMENT_WIDTHS)
        .map(|_| Seg::label("✨"))
        .collect::<Vec<_>>();
    let (widths, total) = SegmentWidths::measure(&heap);
    assert!(widths.is_heap());
    assert_eq!(widths.as_slice(), vec![2; INLINE_SEGMENT_WIDTHS + 1]);
    assert_eq!(total, ((INLINE_SEGMENT_WIDTHS + 1) as u16) * 2);
}

#[test]
fn heap_backed_unicode_strip_keeps_rendered_cells_and_hit_rects_aligned() {
    let mut segments = (0..30).map(|_| Seg::label("a")).collect::<Vec<_>>();
    segments.push(Seg::button(MouseTarget::Global(Action::ToggleHelp), "한"));
    segments.push(Seg::label("·"));
    segments.push(Seg::button(MouseTarget::MouseHelp, "✨"));
    assert!(segments.len() > INLINE_SEGMENT_WIDTHS);

    let app = App::new(100);
    let backend = TestBackend::new(40, 3);
    let mut terminal = Terminal::new(backend).unwrap();
    terminal
        .draw(|frame| {
            render_segments(
                frame,
                &app,
                Rect::new(2, 1, 38, 1),
                &segments,
                Style::default(),
                Style::default(),
                Alignment::Left,
            );
        })
        .unwrap();

    let buffer = terminal.backend().buffer();
    for x in 2..32 {
        assert_eq!(buffer[(x, 1)].symbol(), "a");
    }
    assert_eq!(buffer[(32, 1)].symbol(), "한");
    assert_eq!(buffer[(34, 1)].symbol(), "·");
    assert_eq!(buffer[(35, 1)].symbol(), "✨");

    let help = Some(MouseTarget::Global(Action::ToggleHelp));
    assert_eq!(app.hits.target_at(32, 1), help);
    assert_eq!(app.hits.target_at(33, 1), help);
    assert_eq!(app.hits.target_at(34, 1), None);
    assert_eq!(app.hits.target_at(35, 1), Some(MouseTarget::MouseHelp));
    assert_eq!(app.hits.target_at(36, 1), Some(MouseTarget::MouseHelp));
}
