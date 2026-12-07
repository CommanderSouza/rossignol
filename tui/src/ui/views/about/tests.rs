
use ratatui::Terminal;
use ratatui::backend::TestBackend;

use super::*;

fn buffer_text(terminal: &Terminal<TestBackend>) -> String {
    terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|cell| cell.symbol())
        .collect()
}

fn draw(app: &App, width: u16, height: u16) -> String {
    let backend = TestBackend::new(width, height);
    let mut terminal = Terminal::new(backend).unwrap();
    terminal
        .draw(|frame| render(frame, app, frame.area()))
        .unwrap();
    buffer_text(&terminal)
}

#[test]
fn normal_card_uses_the_external_link_arrow_only() {
    let app = App::new(100);
    let text = draw(&app, 90, 40);
    assert!(text.contains("Rossignol"));
    assert!(text.contains(GITHUB_LABEL));
    assert!(text.contains("↗"));
    assert!(!text.contains("⬆"));
    assert!(!text.contains("↑"));
    assert!(!text.contains("Releases"));
}

#[test]
fn tiny_terminal_renders_without_panic() {
    let app = App::new(100);
    let text = draw(&app, 40, 12);
    assert!(text.contains("Rossignol"));
}

#[test]
fn kv_block_pad_centers_the_widest_row() {
    // Inner width 64 (66-wide card minus borders): 9-cell key column + the 27-cell
    // GitHub value must sit centered with equal-ish air on both sides.
    let pad = kv_left_pad(64);
    assert_eq!(
        pad,
        (64 - (KEY_COL + UnicodeWidthStr::width(GITHUB_LABEL))) / 2
    );
    // Degrades to zero, not underflow, when the card is clamped tiny.
    assert_eq!(kv_left_pad(10), 0);
}
